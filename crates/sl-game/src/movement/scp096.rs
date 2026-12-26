//! SCP-096 target tracker, rage cycle, charge, alternating melee attacks,
//! gate prying and Try Not To Cry.
use super::{MovementEffect, PlayerId, Role, Scp096State, StatId, World};
use crate::{
    damage::{DamageHandler, Kind, Scp096Attack, SPAWN_PROTECTED},
    layout::{self, doors, geometry},
    roles::is_enemy,
    state::PlayerEffectsController,
    subroutines::{AbilityCooldown, Recipients, TolerantAbilityCooldown},
};
use rapier3d::{
    na::{Quaternion, UnitQuaternion},
    prelude::Vector,
};
use sl_core::Server;
use sl_mirror::{NetworkBehaviourRef, NetworkReader, NetworkWriter, WireWrite};
use sl_plugin::api::{Door, Player};
use Scp096State::*;

/// Scp096ChargeAbility.DamageObjects.
const CHARGE_DOOR_DAMAGE: f32 = 750.;
/// Door damage of both Scp096AttackAbility hit handlers.
const SLAP_DOOR_DAMAGE: f32 = 250.;
/// Window damage of the charge and slap hit handlers. Gate prying deals none.
const CHARGE_WINDOW_DAMAGE: f32 = 750.;
const SLAP_WINDOW_DAMAGE: f32 = 500.;
/// Scp096PrygateAbility.MaxDisSqr.
const PRY_MAX_DIS_SQR: f32 = 8.12;
/// Scp096PrygateAbility.DoorKillerHeight and DoorKillerRadius.
const DOOR_KILLER: (f32, f32) = (1.5, 0.2);
/// Scp096MovementModule.PryGateDuration.
const PRY_GATE_DURATION: f32 = 2.;

/// Scp096TryNotToCryAbility prefab fields (_serverDotTolerance,
/// _serverDisTolerance, _maxDistance, _minWidth, _sideOffset,
/// _groundLevelMaxDiff). The client tolerances and _maxVerticalAngle only
/// apply to the local player.
mod cry {
    pub const DOT_TOLERANCE: f32 = -0.2;
    pub const DIS_TOLERANCE: f32 = 0.1;
    pub const MAX_DISTANCE: f32 = 1.55;
    pub const MIN_WIDTH: f32 = 0.4;
    pub const SIDE_OFFSET: f32 = 0.36;
    pub const GROUND_MAX_DIFF: f32 = 0.07;
    /// RadiusTolerance.
    pub const RADIUS_TOLERANCE: f32 = 0.9;
    /// Heights.
    pub const HEIGHTS: [f32; 3] = [0., -0.4, -0.9];
}

#[derive(Default)]
pub(super) struct Rage {
    activation: AbilityCooldown,
    post_rage: AbilityCooldown,
    charge: AbilityCooldown,
    pub(super) cooldown: AbilityCooldown,
    attack: TolerantAbilityCooldown,
    attacking: bool,
    left: bool,
    hit_result: u8,
    audio: u8,
    remaining: f32,
    total: f32,
    transition: f32,
    targets: Vec<u32>,
    dirty: bool,
    hits: Vec<u32>,
    /// Doors the current charge already reached (Scp096HitHandler._hitNetIDs).
    door_hits: Vec<u32>,
    /// Scp096PrygateAbility._syncDoor and the door it resolved to.
    gate: Option<(NetworkBehaviourRef, usize)>,
    /// Scp096MovementModule._gatePrySw.
    prying: f32,
    /// The gate-kill Scp096HitHandler._hitNetIDs.
    gate_hits: Vec<u32>,
    /// Scp096TryNotToCryAbility._syncPoint and _syncRot in world space.
    cry: Option<([f32; 3], UnitQuaternion<f32>)>,
}

impl Rage {
    /// Scp096AttackAbility: Attacking, and whether it is the left hand's turn.
    pub(super) fn swing(&self) -> (bool, bool) {
        (self.attacking, self.left)
    }
}

impl super::Distributor {
    /// Whether any SCP-096 has `id` among its targets.
    pub(crate) fn targeted_by_scp096(&self, id: u32) -> bool {
        self.motors.values().any(|m| m.rage.has_target(id))
    }
}

impl Rage {
    pub(super) fn has_target(&self, id: u32) -> bool {
        self.targets.contains(&id)
    }
    pub(super) fn remove_target(&mut self, id: u32) {
        if let Some(i) = self.targets.iter().position(|&v| v == id) {
            self.targets.remove(i);
            self.dirty = true;
        }
    }
    fn extend(&mut self, seconds: f32) {
        let added = seconds.min(30. - self.total);
        self.total += added;
        self.remaining += added;
    }
    fn clear(&mut self) {
        self.dirty = true;
        self.targets.clear();
    }
}

impl World {
    /// Scp096Role.IsRageState(Distressed).
    pub(crate) fn scp096_distressed(&self, id: u32) -> bool {
        let motor = self.movement.motors.get(&id);
        motor.is_some_and(|m| m.effects.scp096 == Scp096State::Distressed)
    }
    pub(crate) fn scp096_admin_state(&self,id:u32)->String{
        let mut state=NetworkWriter::new();
        self.write_096(id,1,&mut state);
        let [rage,ability]=state.as_slice() else{unreachable!()};
        let rage=["Docile","Distressed","Enraged","Calming"][*rage as usize];
        let ability=["None","TryingNotToCry","Attacking","Charging","PryingGate"][*ability as usize];
        format!("Your current state server-side is: RageState: {rage} | AbilityState: {ability}")
    }

    pub(super) fn write_096(&self, id: u32, index: u8, w: &mut NetworkWriter) {
        let m = &self.movement.motors[&id];
        let rage = &m.rage;
        match index {
            1 => w.write_bytes(&match m.effects.scp096 {
                Calm => [0, 0],
                Distressed => [1, 0],
                Enraged => [2, if rage.attacking { 2 } else { 0 }],
                Charging => [2, 3],
                Calming => [3, 0],
                PryingGate => [2, 4],
                TryingNotToCry => [0, 1],
            }),
            2 => w.write_u8(rage.audio),
            3 => {
                for &target in &rage.targets {
                    if let Some(player) = self.player_id(target) {
                        PlayerId(player).write_to(w).unwrap();
                    }
                }
            }
            4 => w.write_u8(rage.hit_result | if rage.left { 64 } else { 0 }),
            5 => {
                rage.cooldown.write(w);
                rage.charge.write(w);
            }
            6 => w.write_f32(rage.remaining),
            7 => w.write_network_behaviour(rage.gate.map(|g| g.0)),
            8 => rage.activation.write(w),
            _ => {}
        }
    }

    /// Scp096AttackAbility.OnKeyDown: AttackPossible.
    pub(super) fn can_slap(&self, id: u32) -> bool {
        self.movement.motors.get(&id).is_some_and(|m| m.effects.scp096 == Enraged && !m.rage.attacking)
    }
    pub(super) fn sync_096(&self, srv: &mut Server, id: u32, index: u8) {
        let Some(t) = crate::templates::template(Role::Scp096, self.holiday) else {
            return;
        };
        let class = &t.subroutines[usize::from(index) - 1];
        self.server_send_rpc(srv, id, class, Recipients::Ready, |w| {
            self.write_096(id, index, w)
        });
    }

    pub fn enable_rage_input(&mut self, srv: &mut Server, id: u32) {
        if !self
            .current_role(id)
            .is_some_and(|r| r.role == Role::Scp096)
        {
            return;
        }
        self.try_enable_rage_input(srv, id, 10.);
    }

    /// Scp096RageCycleAbility.ServerTryEnableInput.
    pub(crate) fn try_enable_rage_input(&mut self, srv: &mut Server, id: u32, duration: f64) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        m.rage.activation.trigger(srv.local_time(), duration);
        self.sync_096(srv, id, 8);
    }

    /// `looking` is whether the target looked at the face, not hurt it.
    fn add_096_target(&mut self, srv: &mut Server, id: u32, target: u32, looking: bool) {
        if self.movement.motors.get(&id).is_none_or(|m| m.rage.has_target(target)) {
            return;
        }
        let (player, hub) = (Player(id), Player(target));
        if !allowed!(self, srv, Scp096AddingTarget { player, target: hub, looking }) {
            return;
        }
        let rage = &mut self.movement.motors.get_mut(&id).unwrap().rage;
        rage.targets.push(target);
        rage.dirty = true;
        rage.extend(3.);
        self.inventory.gifts.enraged(target, srv.local_time());
        self.sync_096(srv, id, 6);
        self.enable_rage_input(srv, id);
        tell!(self, srv, Scp096AddedTarget { player, target: hub, looking });
    }

    /// OnTargetAttacked also refreshes input for an existing target.
    pub(crate) fn target_attacker(&mut self, srv: &mut Server, id: u32, target: u32) {
        if self
            .movement
            .motors
            .get(&id)
            .is_none_or(|m| m.effects.scp096 == Calming)
        {
            return;
        }
        self.add_096_target(srv, id, target, false);
        self.enable_rage_input(srv, id);
    }

    /// Scp096CharacterModel.Head and the direction it faces.
    fn face(&self, srv: &Server, id: u32) -> Option<(Vector<f32>, Vector<f32>)> {
        let head = self.hitboxes(id, srv.identity(id)?.position.into())?.head()?;
        Some((head, self.movement.motors.get(&id)?.forward(&self.layout)))
    }

    fn observed(&self, srv: &Server, face: Option<(Vector<f32>, Vector<f32>)>, viewer: u32) -> bool {
        let Some((head, forward)) = face else {
            return false;
        };
        let Some(eye) = self.camera(srv, viewer) else {
            return false;
        };
        if self
            .get::<PlayerEffectsController>(viewer, 2)
            .is_some_and(|e| e.values[SPAWN_PROTECTED] != 0)
        {
            return false;
        }
        let towards = eye - head;
        towards.norm_squared() > 1e-10
            && towards.dot(&forward) >= 0.52 * towards.norm()
            && self.sees(srv, viewer, head, 0.02, 50., geometry::SCP_VISION)
    }

    fn check_096_targets(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        let m = &self.movement.motors[&id];
        let state = m.effects.scp096;
        if state == Calming || !m.rage.post_rage.is_ready(srv.local_time()) {
            return;
        }
        let face = self.face(srv, id);
        for &other in ids {
            if !self
                .current_role(other)
                .is_some_and(|r| is_enemy(Role::Scp096.team(), r.role.team()))
            {
                self.movement
                    .motors
                    .get_mut(&id)
                    .unwrap()
                    .rage
                    .remove_target(other);
            } else if state != Charging && self.observed(srv, face, other) {
                self.add_096_target(srv, id, other, true);
            }
        }
        if std::mem::take(&mut self.movement.motors.get_mut(&id).unwrap().rage.dirty) {
            self.sync_096(srv, id, 3);
        }
        if !matches!(state, Calm | TryingNotToCry) {
            return;
        }
        for i in 0..self.movement.motors[&id].rage.targets.len() {
            let target = self.movement.motors[&id].rage.targets[i];
            if self.observed(srv, face, target) {
                self.enable_rage_input(srv, id);
            }
        }
        let rage = &mut self.movement.motors.get_mut(&id).unwrap().rage;
        if rage.activation.is_ready(srv.local_time()) && !rage.targets.is_empty() {
            rage.clear();
            self.sync_096(srv, id, 8);
        }
    }

    pub(crate) fn scp096_input(&mut self, srv: &mut Server, id: u32, index: u8) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let now = srv.local_time();
        let player = Player(id);
        let mut seconds = 20.;
        match (index, m.effects.scp096) {
            (8, Calm | TryingNotToCry) if !m.rage.activation.is_ready(now) => {
                let Some(asked) = ask!(self, srv, Scp096Enraging { player, seconds }) else {
                    return;
                };
                seconds = crate::plugins::finite(asked.seconds).max(0.);
            }
            (5, Enraged)
                if !m.rage.attacking
                    && m.rage.cooldown.is_ready(now)
                    && !allowed!(self, srv, Scp096Charging { player }) =>
            {
                return;
            }
            _ => {}
        }
        let m = self.movement.motors.get_mut(&id).unwrap();
        let rage = &mut m.rage;
        let mut enraged = false;
        match (index, m.effects.scp096) {
            // CanStartCycle only checks the Docile rage state; Try Not To Cry
            // fails its next ServerValidate once the rage changes.
            (8, Calm | TryingNotToCry) if !rage.activation.is_ready(now) => {
                rage.transition = 6.1;
                rage.remaining = seconds;
                rage.total = seconds;
                rage.extend(rage.targets.len().saturating_sub(3) as f32);
                m.effects.scp096 = Distressed;
                enraged = true;
            }
            (8, Enraged | Charging | PryingGate) => {
                rage.remaining = 0.;
                rage.total = 0.;
                rage.transition = 5.;
                rage.post_rage.trigger(now, 6.);
                rage.clear();
                rage.attacking = false;
                let charging = m.effects.scp096 == Charging;
                m.effects.scp096 = Calming;
                if charging {
                    rage.cooldown.trigger(now, 5.);
                    self.sync_096(srv, id, 5);
                }
                self.clamp_rage_shield(srv, id);
            }
            (5, Enraged) if !rage.attacking && rage.cooldown.is_ready(now) => {
                rage.hits.clear();
                rage.door_hits.clear();
                rage.charge.trigger(now, 1.);
                m.effects.scp096 = Charging;
            }
            _ => return,
        }
        self.sync_096(srv, id, 1);
        self.sync_096(srv, id, if index == 5 { 5 } else { 6 });
        if enraged {
            tell!(self, srv, Scp096Enraged { player, seconds });
        } else if index == 5 {
            tell!(self, srv, Scp096Charged { player });
        }
    }

    fn clamp_rage_shield(&mut self, srv: &mut Server, id: u32) {
        let max = self.hume_provider(srv, id).0;
        let current = self.stats(id).unwrap().cur(StatId::HumeShield);
        self.set_hume(srv, id, current.min(max));
    }

    pub(super) fn tick_096(&mut self, srv: &mut Server, id: u32, dt: f32, ids: &[u32]) {
        if !self.movement.active(id) {
            return;
        }
        self.check_096_targets(srv, id, ids);
        let m = self.movement.motors.get_mut(&id).unwrap();
        let prev = m.effects.scp096;
        let now = srv.local_time();
        let rage = &mut m.rage;
        match prev {
            Distressed | Calming => {
                rage.transition -= dt;
                if rage.transition < 0. {
                    m.effects.scp096 = if prev == Distressed { Enraged } else { Calm };
                    if prev == Distressed {
                        self.clamp_rage_shield(srv, id);
                    }
                    self.sync_096(srv, id, 1);
                }
            }
            Enraged | Charging | PryingGate => {
                if rage.remaining > 0. {
                    rage.remaining = (rage.remaining - dt).max(0.);
                    if rage.remaining == 0. {
                        self.scp096_input(srv, id, 8);
                        return;
                    }
                }
                if prev == Charging && rage.charge.is_ready(now) {
                    rage.cooldown.trigger(now, 5.);
                    m.effects.scp096 = Enraged;
                    self.sync_096(srv, id, 1);
                    self.sync_096(srv, id, 5);
                } else if prev == Charging {
                    self.charge_hits(srv, id, ids);
                } else if prev == PryingGate {
                    // Scp096MovementModule.UpdateGatePrying, then Scp096PrygateAbility.Update.
                    rage.prying += dt;
                    if rage.prying > PRY_GATE_DURATION {
                        m.effects.scp096 = Enraged;
                        self.sync_096(srv, id, 1);
                    } else {
                        self.gate_kill(srv, id, ids);
                    }
                } else if rage.attacking && rage.attack.base.is_ready(now) {
                    rage.attacking = false;
                    self.sync_096(srv, id, 1);
                }
            }
            TryingNotToCry => {
                if !self.validate_cry(srv, id) {
                    self.stop_crying(srv, id);
                }
            }
            Calm => {}
        }
    }

    pub(super) fn tick_concussion(&mut self, id: u32, dt: f32) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        if m.concussion <= 0. {
            return;
        }
        m.concussion = (m.concussion - dt).max(0.);
        if m.concussion == 0. {
            self.set_movement_effect(id, MovementEffect::Concussed, 0);
        }
    }

    /// Scp096HitHandler.AttackHitboxIdentity with each ability's damage and
    /// OnPlayerHit concussion.
    fn hit_096(&mut self, srv: &mut Server, id: u32, victim: u32, attack: Scp096Attack) -> u8 {
        let target = self.movement.motors[&id].rage.has_target(victim);
        let (amount, duration) = match (attack, target) {
            (Scp096Attack::Charge, true) => (90., 10.),
            (Scp096Attack::Charge, false) => (35., 4.),
            // Scp096PrygateAbility.HumanDamage, with no concussion.
            (Scp096Attack::GateKill, _) => (200., 0.),
            (_, true) => (60., 2.5),
            (_, false) => return 0,
        };
        let (player, hub) = (Player(id), Player(victim));
        if !allowed!(self, srv, Scp096Attacking { player, target: hub }) {
            return 0;
        }
        let h = DamageHandler::new(Kind::Scp096(attack), amount, self.footprint(id));
        if !self.deal_damage(srv, victim, h) {
            return 0;
        }
        tell!(self, srv, Scp096Attacked { player, target: hub });
        if self.is_dead(victim) {
            return 12;
        }
        if duration == 0. {
            return 4;
        }
        if let Some(m) = self.movement.motors.get_mut(&victim) {
            m.concussion = duration;
            self.set_movement_effect(victim, MovementEffect::Concussed, 1);
        }
        4
    }

    /// Scp096HitHandler.ProcessHits: a hitbox counts when its CenterOfMass is visible.
    fn any_visible(&self, camera: Vector<f32>, boxes: &super::hitboxes::Posed, touched: &[usize]) -> bool {
        touched.iter().any(|&i| {
            !self
                .layout
                .scene
                .obstructed(camera.into(), boxes.center(i).into(), geometry::ATTACK)
        })
    }

    fn charge_hits(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        let Some(camera) = self.camera(srv, id) else {
            return;
        };
        let origin = Vector::from(srv.identity(id).unwrap().position);
        let yaw = self.movement.motors[&id].yaw(&self.layout).to_radians();
        let rotation = UnitQuaternion::from_axis_angle(&Vector::y_axis(), yaw);
        let hitbox = layout::charge_box();
        let center = origin + rotation * Vector::from(hitbox.offset);
        let mut result = 0;
        for &other in ids {
            if !self
                .current_role(other)
                .is_some_and(|r| is_enemy(Role::Scp096.team(), r.role.team()))
            {
                continue;
            }
            let Some(pos) = srv.identity(other).map(|i| Vector::from(i.position)) else {
                continue;
            };
            let Some(boxes) = self.hitboxes(other, pos) else {
                continue;
            };
            let touched = boxes.overlap_box(center, hitbox.extents.into(), rotation);
            if !self.any_visible(camera, &boxes, &touched) {
                continue;
            }
            let hits = &mut self.movement.motors.get_mut(&id).unwrap().rage.hits;
            if hits.contains(&other) {
                continue;
            }
            hits.push(other);
            result |= self.hit_096(srv, id, other, Scp096Attack::Charge);
        }
        // Scp096HitHandler.CheckDoorHit: door hits only feed the HitResult
        // property, so they add neither a hitmarker nor attack audio.
        let hit = self.leaves_in_box(center.into(), hitbox.extents, rotation);
        self.damage_096_doors(srv, id, hit, CHARGE_DOOR_DAMAGE, true);
        let panes = self.layout.scene.overlap_glass(
            &rapier3d::prelude::Isometry::from_parts(center.into(), rotation),
            &rapier3d::prelude::Cuboid::new(hitbox.extents.into()),
        );
        result |= self.strike_096_windows(srv, id, camera, panes, CHARGE_WINDOW_DAMAGE, true);
        if result != 0 {
            self.hitmarker(srv, id, true);
            self.movement.motors.get_mut(&id).unwrap().rage.audio = result;
            self.sync_096(srv, id, 2);
        }
    }
}

impl World {
    /// Read the complete backtrack list before changing state. The bounded poses
    /// are only used for this overlap test, leaving the authoritative motors intact.
    pub(crate) fn slap_096(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        let now = srv.local_time();
        if m.effects.scp096 != Enraged || m.rage.attacking || !m.rage.attack.tolerant_is_ready(now)
        {
            return;
        }
        let Ok(wp) = r.read_u8() else { return };
        let Some(melee) = self.read_melee(srv, id, r, wp, false) else {
            return;
        };
        let m = self.movement.motors.get_mut(&id).unwrap();
        m.rage.left = !m.rage.left;
        m.rage.attacking = true;
        let attack = if m.rage.left {
            Scp096Attack::SlapLeft
        } else {
            Scp096Attack::SlapRight
        };
        self.sync_096(srv, id, 1);
        let mut result = 0;
        for other in self.hub_ids() {
            if !self.movement.motors[&id].rage.has_target(other)
                || !self
                    .current_role(other)
                    .is_some_and(|r| is_enemy(Role::Scp096.team(), r.role.team()))
            {
                continue;
            }
            if melee.score(self, srv, other, 1., 1.2).is_some() {
                result |= self.hit_096(srv, id, other, attack);
            }
        }
        // Scp096HitHandler.CheckDoorHit for the attack sphere.
        let center = melee.camera + melee.rotation * Vector::z() * SPHERE_OFFSET;
        let hit = self.leaves_in_sphere(center.into(), SPHERE_RADIUS);
        self.damage_096_doors(srv, id, hit, SLAP_DOOR_DAMAGE, false);
        let panes = self.layout.scene.glass_in_sphere(center, SPHERE_RADIUS);
        result |= self.strike_096_windows(srv, id, melee.camera, panes, SLAP_WINDOW_DAMAGE, false);
        let rage = &mut self.movement.motors.get_mut(&id).unwrap().rage;
        rage.hit_result = result;
        rage.audio = result;
        rage.attack.trigger(now, f64::from(0.6f32));
        self.sync_096(srv, id, 2);
        self.sync_096(srv, id, 4);
    }
}

/// Scp096AttackAbility._sphereHitboxOffset and _sphereHitboxRadius.
const SPHERE_OFFSET: f32 = 1.;
const SPHERE_RADIUS: f32 = 1.2;

impl World {
    /// Scp096HitHandler.AttackWindow, once per handler clear. The line of
    /// sight ignores the Glass layer. Returns Scp096HitResult.Window.
    fn strike_096_windows(
        &mut self,
        srv: &mut Server,
        id: u32,
        camera: Vector<f32>,
        panes: Vec<geometry::glass::Pane>,
        damage: f32,
        charge: bool,
    ) -> u8 {
        let mut result = 0;
        let mut struck = Vec::new();
        for pane in panes {
            if self.layout.scene.obstructed(camera.into(), pane.center.into(), geometry::VISION) {
                continue;
            }
            let net = self.window_net(pane.window);
            let hits = if charge {
                &mut self.movement.motors.get_mut(&id).unwrap().rage.hits
            } else {
                &mut struck
            };
            if hits.contains(&net) {
                continue;
            }
            hits.push(net);
            let attacker = self.footprint(id);
            if self.damage_window(srv, pane.window, damage, Some(&attacker)) {
                result = 1;
            }
        }
        result
    }

    /// Scp096HitHandler.CheckDoorHit: every IDamageableDoor once per handler
    /// clear. Fully open breakable doors are skipped after being recorded.
    fn damage_096_doors(&mut self, srv: &mut Server, id: u32, hit: Vec<usize>, damage: f32, charge: bool) {
        for door in hit {
            if charge {
                let hits = &mut self.movement.motors.get_mut(&id).unwrap().rage.door_hits;
                let net = self.doors.list[door].views[0].0;
                if hits.contains(&net) {
                    continue;
                }
                hits.push(net);
            }
            if self.doors.list[door].kind == doors::Kind::Breakable && self.doors.exact(door) == 1. {
                continue;
            }
            self.damage_door(srv, door, damage, doors::damage::SCP_096, Some(id));
        }
    }

    /// Scp096PrygateAbility.ServerProcessCmd and, through the host's own
    /// ClientProcessRpc, Scp096MovementModule.SetTargetGate. Every PryableDoor
    /// prefab in this build has two PryPositions, so SetTargetGate always
    /// enters PryingGate.
    pub(crate) fn pry_096(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        // RageState Enraged with any AbilityState but PryingGate.
        if !matches!(m.effects.scp096, Enraged | Charging) {
            return;
        }
        let Ok(Some(reference)) = r.read_network_behaviour() else {
            return;
        };
        let Some(door) = self
            .doors
            .find_view(reference.net_id, usize::from(reference.component_index))
        else {
            return;
        };
        // ReadNetworkBehaviour<PryableDoor> yields null for other components.
        if self.doors.list[door].kind != doors::Kind::Pryable
            || self.doors.list[door].vars.target
            || self.doors.exact(door) > 0.
        {
            return;
        }
        let Some(position) = srv.identity(id).map(|i| Vector::from(i.position)) else {
            return;
        };
        if (self.doors.list[door].position.coords - position).norm_squared() > PRY_MAX_DIS_SQR {
            return;
        }
        let (player, gate) = (Player(id), Door(door as u32));
        if !allowed!(self, srv, Scp096PryingGate { player, door: gate }) || !self.try_pry_gate(srv, door, id) {
            return;
        }
        let m = self.movement.motors.get_mut(&id).unwrap();
        m.rage.gate_hits.clear();
        m.rage.gate = Some((reference, door));
        m.rage.prying = 0.;
        // The Attacking and Charging ability states are replaced; neither
        // ability's Update acts once the state has changed.
        m.rage.attacking = false;
        m.effects.scp096 = PryingGate;
        self.sync_096(srv, id, 7);
        self.sync_096(srv, id, 1);
        tell!(self, srv, Scp096PriedGate { player, door: gate });
    }

    /// Scp096PrygateAbility.Update: Scp096HitHandler.DamageSphere at the gate.
    fn gate_kill(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        let Some((_, door)) = self.movement.motors[&id].rage.gate else {
            return;
        };
        let Some(camera) = self.camera(srv, id) else {
            return;
        };
        let (height, radius) = DOOR_KILLER;
        let center = self.doors.list[door].position.coords + Vector::y() * height;
        let mut result = 0;
        for &other in ids {
            if !self
                .current_role(other)
                .is_some_and(|r| is_enemy(Role::Scp096.team(), r.role.team()))
            {
                continue;
            }
            let Some(pos) = srv.identity(other).map(|i| Vector::from(i.position)) else {
                continue;
            };
            let Some(boxes) = self.hitboxes(other, pos) else {
                continue;
            };
            let touched = boxes.overlap_sphere(center, radius);
            if !self.any_visible(camera, &boxes, &touched) {
                continue;
            }
            let hits = &mut self.movement.motors.get_mut(&id).unwrap().rage.gate_hits;
            if hits.contains(&other) {
                continue;
            }
            hits.push(other);
            result |= self.hit_096(srv, id, other, Scp096Attack::GateKill);
        }
        if result != 0 {
            self.movement.motors.get_mut(&id).unwrap().rage.audio = result;
            self.sync_096(srv, id, 2);
            self.hitmarker(srv, id, true);
        }
    }

    /// Scp096TryNotToCryAbility.ServerProcessCmd: an empty payload cancels,
    /// otherwise the claimed RelativePosition and waypoint-relative camera
    /// rotation are stored and validated.
    pub(crate) fn try_not_to_cry(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        if r.remaining() == 0 {
            m.rage.cry = None;
            self.stop_crying(srv, id);
            return;
        }
        let claim = (|| {
            let wp = r.read_u8().ok()?;
            let position = self.read_axes(r, wp)?;
            let [x, y, z, w] = [
                r.read_f32().ok()?,
                r.read_f32().ok()?,
                r.read_f32().ok()?,
                r.read_f32().ok()?,
            ];
            let q = Quaternion::new(w, x, y, z);
            if !q.norm_squared().is_finite() || q.norm_squared() < 1e-8 {
                return None;
            }
            // WaypointBase.GetWorldspaceRotation.
            let rotation = self.layout.anchor_rotation(wp) * UnitQuaternion::new_normalize(q);
            Some((position, rotation))
        })();
        self.movement.motors.get_mut(&id).unwrap().rage.cry = claim;
        let valid = self.validate_cry(srv, id);
        if valid && self.movement.motors[&id].effects.scp096 == Calm {
            let player = Player(id);
            if allowed!(self, srv, Scp096TryingNotToCry { player }) {
                self.movement.motors.get_mut(&id).unwrap().effects.scp096 = TryingNotToCry;
                self.sync_096(srv, id, 1);
                tell!(self, srv, Scp096TriedNotToCry { player });
            }
        } else if !valid {
            self.stop_crying(srv, id);
        }
    }

    /// IsActive = false: CastRole.ResetAbilityState while still trying not to cry.
    fn stop_crying(&mut self, srv: &mut Server, id: u32) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        if m.effects.scp096 == TryingNotToCry {
            m.effects.scp096 = Calm;
            self.sync_096(srv, id, 1);
            tell!(self, srv, Scp096StartedCrying { player: Player(id) });
        }
    }

    /// Scp096TryNotToCryAbility.ServerValidate under an FpcBacktracker.
    fn validate_cry(&self, srv: &Server, id: u32) -> bool {
        let Some(m) = self.movement.motors.get(&id) else {
            return false;
        };
        if !matches!(m.effects.scp096, Calm | TryingNotToCry) {
            return false;
        }
        let Some((claimed, rotation)) = m.rage.cry else {
            return false;
        };
        let Some(position) = self.backtracked_position(srv, id, claimed, 0.1, 0.15, true) else {
            return false;
        };
        let position = Vector::from(position);
        m.grounded
            && self.cry_ground(m, position, rotation)
            && self.cry_wall(position + Vector::y() * m.camera_height(), rotation)
    }

    /// Physics.Raycast against Door, Glass and Default; origins inside a
    /// collider are ignored like Unity does.
    fn cry_ray(&self, origin: Vector<f32>, dir: Vector<f32>, max: f32) -> Option<sl_physics::Contact> {
        self.layout
            .scene
            .sphere_cast(origin.into(), 0., dir * max, geometry::ATTACK as u32)
            .filter(|c| c.distance > 0.)
    }

    /// Scp096TryNotToCryAbility.ValidateGround: four rays below the
    /// controller's rim must land within _groundLevelMaxDiff of each other.
    fn cry_ground(&self, m: &super::Motor, position: Vector<f32>, rotation: UnitQuaternion<f32>) -> bool {
        let (half, radius) = m.body();
        let reach = radius * cry::RADIUS_TOLERANCE;
        let forward = rotation * Vector::z();
        let yaw = forward.x.atan2(forward.z);
        let body = UnitQuaternion::from_axis_angle(&Vector::y_axis(), yaw);
        let (forward, right) = (body * Vector::z(), body * Vector::x());
        let (mut min, mut max) = (f32::MAX, 0f32);
        for offset in [forward, right, -forward, -right] {
            let Some(hit) = self.cry_ray(position + offset * reach, -Vector::y(), 2. * half) else {
                return false;
            };
            min = min.min(hit.distance);
            max = max.max(hit.distance);
            if max - min > cry::GROUND_MAX_DIFF {
                return false;
            }
        }
        true
    }

    /// Scp096TryNotToCryAbility.ValidateWall with the server tolerances.
    fn cry_wall(&self, camera: Vector<f32>, rotation: UnitQuaternion<f32>) -> bool {
        let mut forward = rotation * Vector::z();
        forward.y = 0.;
        let magnitude = forward.norm();
        if magnitude == 0. {
            return false;
        }
        forward /= magnitude;
        let Some(hit) = self.cry_ray(camera, forward, cry::MAX_DISTANCE) else {
            return false;
        };
        // sl_physics reports the surface normal facing the incoming ray.
        let normal = hit.normal;
        if forward.dot(&normal) > cry::DOT_TOLERANCE {
            return false;
        }
        // Physics.CheckCapsule from SideOffset below to the lowest height,
        // sampled as overlapping spheres along the segment.
        let base = camera + normal * cry::MIN_WIDTH;
        let start = base - Vector::y() * cry::SIDE_OFFSET;
        let end = base + Vector::y() * (cry::HEIGHTS[2] + cry::SIDE_OFFSET);
        for t in [0., 0.5, 1.] {
            let center = start.lerp(&end, t);
            if self
                .layout
                .scene
                .overlap(center.into(), cry::SIDE_OFFSET, geometry::ATTACK as u32)
            {
                return false;
            }
        }
        // Offsets: Quaternion.Euler(0, ±90, 0) * normal, then the unset zero vector.
        let side = |angle: f32| {
            UnitQuaternion::from_axis_angle(&Vector::y_axis(), angle.to_radians()) * normal
        };
        let offsets = [side(90.), side(-90.), Vector::zeros()];
        let (mut min, mut max) = (f32::MAX, 0f32);
        for offset in offsets {
            for height in cry::HEIGHTS {
                let origin = offset * cry::SIDE_OFFSET + normal + camera + Vector::y() * height;
                let Some(hit) = self.cry_ray(origin, -normal, cry::MAX_DISTANCE) else {
                    return false;
                };
                min = min.min(hit.distance);
                max = max.max(hit.distance);
                if max - min > cry::DIS_TOLERANCE {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        damage::{translations, Firearm},
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };
    use rapier3d::prelude::ColliderBuilder;

    fn input(l: &mut Lobby, index: u8, payload: Vec<u8>) {
        l.world.process_subroutine(
            &mut l.server,
            l.players[0],
            Received {
                index,
                role: Role::Scp096 as i8,
                target: 0,
                payload,
            },
        );
    }

    async fn setup() -> Lobby {
        let mut l = Lobby::new(3, Default::default()).await;
        let (id, target, other) = (l.players[0], l.players[1], l.players[2]);
        l.set_role(id, Role::Scp096);
        l.set_role(target, Role::ClassD);
        l.set_role(other, Role::ClassD);
        l.world.movement.motors.get_mut(&target).unwrap().look[0] = 32768;
        l.server.identity_mut(id).unwrap().position = [0.; 3];
        l.server.identity_mut(target).unwrap().position = [0., 0., 4.];
        l.server.identity_mut(other).unwrap().position = [1., 0., 4.];
        l.drain();
        l
    }

    #[tokio::test]
    async fn plugins_follow_the_rage() {
        use sl_plugin::{events::Scp096ChangedState, types::Scp096State};
        let mut l = setup().await;
        let id = l.players[0];
        let spy = crate::plugins::tests::Spy::new(&mut l);
        let frame = |l: &mut Lobby, seconds: f32| {
            l.world.tick_096(&mut l.server, id, seconds, &l.players);
            l.world.update_plugins(&mut l.server, seconds);
            spy.took::<Scp096ChangedState>().into_iter().map(|e| e.state).collect::<Vec<_>>()
        };
        assert_eq!(frame(&mut l, 0.01), []);
        input(&mut l, 8, vec![]);
        assert_eq!(frame(&mut l, 0.01), [Scp096State::Distressed]);
        assert_eq!(frame(&mut l, 0.01), []);
        assert_eq!(frame(&mut l, 6.11), [Scp096State::Enraged]);
    }

    #[tokio::test]
    async fn observation_opens_input_and_charge_hits_each_hub_once() {
        let mut l = setup().await;
        let (id, target, other) = (l.players[0], l.players[1], l.players[2]);
        input(&mut l, 8, vec![]);
        assert_eq!(l.world.movement.motors[&id].effects.scp096, Calm);
        l.world.tick_096(&mut l.server, id, 0.01, &l.players);
        let msgs = l.outgoing(id, MESSAGE);
        assert_eq!(msgs.iter().map(|p| p[2]).collect::<Vec<_>>(), [6, 8, 3, 8]);
        assert_eq!(
            &msgs[2][5..],
            &[1, l.world.player_id(target).unwrap() as u8]
        );
        assert_eq!(&msgs[0][6..], &3f32.to_le_bytes());
        input(&mut l, 8, vec![]);
        l.world.tick_096(&mut l.server, id, 6.11, &l.players);
        assert_eq!(l.world.movement.motors[&id].effects.scp096, Enraged);
        l.world
            .movement
            .motors
            .get_mut(&id)
            .unwrap()
            .modifiers
            .scp096 = Enraged;
        assert!(l.world.validate_visibility(&l.server, id, target).0);
        assert!(!l.world.validate_visibility(&l.server, id, other).0);
        input(&mut l, 5, vec![]);
        l.server.identity_mut(target).unwrap().position = [-0.25, 0., 1.];
        l.server.identity_mut(other).unwrap().position = [0.25, 0., 1.];
        l.drain();
        for _ in 0..2 {
            l.world.tick_096(&mut l.server, id, 0.01, &l.players);
        }
        assert_eq!(l.world.stats(target).unwrap().cur(StatId::Health), 10.);
        assert_eq!(l.world.stats(other).unwrap().cur(StatId::Health), 65.);
        assert_eq!(l.world.movement.motors[&target].concussion, 10.);
        assert_eq!(l.world.movement.motors[&other].concussion, 4.);
        let packets = l.outgoing(id, MESSAGE);
        assert_eq!(packets.len(), 1);
        assert_eq!(
            &packets[0][2..],
            &[2, l.world.player_id(id).unwrap() as u8, 9, 1, 4]
        );
        assert_eq!(l.outgoing(target, "Hitmarker+HitmarkerMessage").len(), 0);
        l.world.tick_concussion(other, 4.);
        assert_eq!(
            l.world
                .get::<PlayerEffectsController>(other, 2)
                .unwrap()
                .values[9],
            0
        );
        input(&mut l, 8, vec![]);
        let rage = &l.world.movement.motors[&id].rage;
        assert!(rage.targets.is_empty());
        assert_eq!(rage.post_rage.next_use, 6.);
        assert_eq!(rage.cooldown.next_use, 5.);
    }

    #[tokio::test]
    async fn the_look_check_uses_the_head_of_the_model() {
        let mut l = setup().await;
        let id = l.players[0];
        l.world.movement.motors.get_mut(&id).unwrap().scale = [1., 2., 1.];
        let at = Vector::new(3., 1., 5.);
        let posed = l.world.hitboxes(id, at).unwrap();
        let head = posed.head().unwrap() - at;
        assert!((head.y - 2. * 0.82466).abs() < 1e-3);
        let yaw = l.world.movement.motors[&id].yaw(&l.world.layout).to_radians();
        let forward = Vector::new(yaw.sin(), 0., yaw.cos());
        assert!((head.dot(&forward) - 0.39417).abs() < 1e-3);
        let human = l.world.hitboxes(l.players[1], at).unwrap();
        assert!(human.head().is_none());
    }

    #[tokio::test]
    async fn blockers_and_damage_targets_respect_distinct_rules() {
        let mut l = setup().await;
        let (id, target, other) = (l.players[0], l.players[1], l.players[2]);
        let scene = &mut l.world.layout.scene;
        scene.colliders.insert(
            ColliderBuilder::cuboid(1., 2., 0.1)
                .translation(Vector::new(0., 0., 2.))
                .user_data(32),
        );
        scene.queries.update(&scene.colliders);
        assert!(!l.world.observed(&l.server, l.world.face(&l.server, id), target));
        assert!(!l.world.observed(&l.server, l.world.face(&l.server, id), other));
        l.world.deal_damage(
            &mut l.server,
            id,
            DamageHandler::universal(5., translations::UNKNOWN),
        );
        assert!(l.world.movement.motors[&id].rage.targets.is_empty());
        let hit = DamageHandler::new(
            Kind::Firearm(Firearm::default()),
            5.,
            l.world.footprint(other),
        );
        assert!(l.world.deal_damage(&mut l.server, id, hit.clone()));
        assert!(l.world.deal_damage(&mut l.server, id, hit));
        let rage = &l.world.movement.motors[&id].rage;
        assert_eq!(rage.targets, [other]);
        assert_eq!((rage.remaining, rage.activation.next_use), (3., 10.));
        input(&mut l, 8, vec![]);
        l.world.tick_096(&mut l.server, id, 6.11, &l.players);
        assert_eq!(l.world.movement.motors[&id].rage.remaining, 20.);
        l.set_role(other, Role::Spectator);
        l.world.tick_096(&mut l.server, id, 0.01, &l.players);
        assert!(l.world.movement.motors[&id].rage.targets.is_empty());
    }

    fn enraged(l: &mut Lobby) -> u32 {
        let id = l.players[0];
        l.world.movement.motors.get_mut(&id).unwrap().effects.scp096 = Enraged;
        l.world.movement.motors.get_mut(&id).unwrap().rage.remaining = 20.;
        id
    }

    #[tokio::test]
    async fn prying_a_gate_opens_it_and_kills_inside_it() {
        let mut l = setup().await;
        l.world.spawn_host(&mut l.server);
        let id = enraged(&mut l);
        let target = l.players[1];
        l.world.server_set_effect(target, SPAWN_PROTECTED, 0);
        let gate = (0..l.world.doors.len())
            .find(|&i| {
                let d = &l.world.doors.list[i];
                d.kind == doors::Kind::Pryable && !d.vars.target && d.vars.locks == 0
            })
            .unwrap();
        let at = l.world.door_position(gate);
        let (net, component) = l.world.doors.list[gate].primary();
        let mut w = NetworkWriter::new();
        w.write_network_behaviour(Some(NetworkBehaviourRef { net_id: net, component_index: component as u8 }));
        // Out of MaxDisSqr.
        l.server.identity_mut(id).unwrap().position = [at[0] + 3., at[1] + 1., at[2]];
        input(&mut l, 7, w.as_slice().to_vec());
        assert_eq!(l.world.movement.motors[&id].effects.scp096, Enraged);
        let front = l.world.doors.list[gate].forward;
        l.server.identity_mut(id).unwrap().position = [at[0] + front.x * 1.5, at[1] + 1., at[2] + front.z * 1.5];
        l.server.identity_mut(target).unwrap().position = [at[0], at[1] + 1., at[2]];
        input(&mut l, 7, w.as_slice().to_vec());
        assert_eq!(l.world.movement.motors[&id].effects.scp096, PryingGate);
        let targets = l.players.clone();
        l.world.tick_096(&mut l.server, id, 0.1, &targets);
        l.world.tick_096(&mut l.server, id, 2., &targets);
        assert_eq!(l.world.movement.motors[&id].effects.scp096, Enraged);
    }

    #[tokio::test]
    async fn trying_not_to_cry_needs_a_flat_wall_and_doubles_the_shield() {
        let mut l = setup().await;
        let id = l.players[0];
        let far = [0., 5000., 0.];
        for p in &l.players[1..] {
            l.server.identity_mut(*p).unwrap().position = [0., 4000., 0.];
        }
        l.server.identity_mut(id).unwrap().position = far;
        l.world.movement.motors.get_mut(&id).unwrap().grounded = true;
        let camera = l.world.camera(&l.server, id).unwrap();
        let mut w = NetworkWriter::new();
        l.world.layout.relative(far, 0.).unwrap().write_position(&mut w);
        for c in [0., 0., 0., 1f32] {
            w.write_f32(c);
        }
        let cmd = w.as_slice().to_vec();
        input(&mut l, 9, cmd.clone());
        assert!(!l.world.trying_not_to_cry(id));
        let half = l.world.movement.motors[&id].body().0;
        let scene = &mut l.world.layout.scene;
        let solid = |c: ColliderBuilder| c.user_data(1 | 2);
        scene.colliders.insert(solid(ColliderBuilder::cuboid(5., 5., 0.1).translation(Vector::new(0., 5000., camera.z + 0.6))));
        scene.colliders.insert(solid(ColliderBuilder::cuboid(5., 0.1, 5.).translation(Vector::new(0., 5000. - half - 0.15, 0.))));
        scene.queries.update(&scene.colliders);
        input(&mut l, 9, cmd);
        assert!(l.world.trying_not_to_cry(id));
        l.world.stats_mut(id).set(StatId::HumeShield, 0., 0.);
        let crying = l.world.hume_provider(&l.server, id).1;
        input(&mut l, 9, vec![]);
        assert!(!l.world.trying_not_to_cry(id));
        assert_eq!(l.world.hume_provider(&l.server, id).1 * 2., crying);
    }

    #[tokio::test]
    async fn slap_backtrack_and_alternating_direction() {
        let mut l = setup().await;
        let (id, target, other) = (l.players[0], l.players[1], l.players[2]);
        l.world.tick_096(&mut l.server, id, 0.01, &l.players);
        input(&mut l, 8, vec![]);
        l.world.tick_096(&mut l.server, id, 6.11, &l.players);
        l.server.identity_mut(target).unwrap().position = [0., 0., 1.];
        l.server.identity_mut(other).unwrap().position = [0., 0., 1.];
        let mut payload = vec![32, 0, 0, 0, 0, 0, 0];
        payload.extend([0; 12]);
        payload.extend(1f32.to_le_bytes());
        input(&mut l, 4, payload[..22].to_vec());
        assert!(!l.world.movement.motors[&id].rage.attacking);
        l.drain();
        input(&mut l, 4, payload.clone());
        let packets = l.outgoing(id, MESSAGE);
        assert_eq!(&packets[0][6..], &[2, 2]);
        assert_eq!(&packets[2][6..], &[68]);
        assert_eq!(l.world.stats(target).unwrap().cur(StatId::Health), 40.);
        assert_eq!(l.world.stats(other).unwrap().cur(StatId::Health), 100.);
        input(&mut l, 4, payload.clone());
        assert_eq!(l.world.stats(target).unwrap().cur(StatId::Health), 40.);
        l.world
            .movement
            .motors
            .get_mut(&id)
            .unwrap()
            .rage
            .attack
            .base
            .next_use = 0.;
        l.world.tick_096(&mut l.server, id, 0.01, &l.players);
        input(&mut l, 4, payload);
        assert!(l.world.is_dead(target));
        let rage = &l.world.movement.motors[&id].rage;
        assert!(!rage.left);
        assert_eq!(rage.hit_result, 12);
    }
}
