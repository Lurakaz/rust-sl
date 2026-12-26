//! SCP-939: Scp939FocusAbility, Scp939ClawAbility, Scp939LungeAbility,
//! Scp939AmnesticCloudAbility with its hazard instance, Scp939Motor speed
//! rules, MimicPointController, EnvironmentalMimicry, MimicryRecorder and
//! MimicryTransmitter.
use super::{Role, World};
use crate::{
    damage::{translations, DamageHandler, Kind},
    layout::geometry,
    roles::{is_enemy, SpawnPoint, Team},
    state::PlayerEffectsController,
    subroutines::{AbilityCooldown, Recipients, TolerantAbilityCooldown},
    templates::{evaluate, Curve},
    world::{Behaviour, Component},
};
use rapier3d::prelude::Vector;
use sl_core::{Identity, Server, RELIABLE};
use sl_mirror::{rpc::function_hash, sync, NetworkReader, NetworkWriter, Result};
use sl_plugin::{
    api::{Hazard, Player},
    types::LungeState,
};

// Scp939FocusAbility.
const FOCUS_TRANSITION: f32 = 0.5;
const FOCUS_RESEND: f64 = 1.5;
const FOCUS_TIME_TOLERANCE: f32 = 3.5;
const FOCUS_TOLERANCE_OFFSET: f32 = 0.13;
const SOUNDTRACK_MUTE: usize = 34;
// Scp939ClawAbility (prefab: _detectionRadius 0.93, _detectionOffset 0.74).
const CLAW_DAMAGE: f32 = 40.;
const CLAW_COOLDOWN: f64 = 0.72;
const CLAW_RADIUS: f32 = 0.93;
const CLAW_OFFSET: f32 = 0.74;
// Scp939LungeAbility prefab fields.
const HARSH_LANDING: f32 = 0.9;
const LUNGE_ANGLE: f32 = 45.;
const OVERALL_TOLERANCE: f32 = 0.8;
const BOTTOM_TOLERANCE: f32 = 1.7;
const SECONDARY_RANGE_SQR: f32 = 6.5;
const LUNGE_DAMAGE: f32 = 120.;
const SECONDARY_DAMAGE: f32 = 30.;
pub(super) const LUNGE_NONE: u8 = 0;
const LUNGE_TRIGGERED: u8 = 1;
const LUNGE_LAND_HIT: u8 = 2;
const LUNGE_LAND_REGULAR: u8 = 3;
const LUNGE_LAND_HARSH: u8 = 4;
// Scp939AmnesticCloudAbility (_failedCooldown 4, _placedCooldown 80).
const CLOUD_FAILED_COOLDOWN: f64 = 4.;
const CLOUD_PLACED_COOLDOWN: f64 = 80.;
// Scp939AmnesticCloudInstance (resources.assets 83208).
pub(crate) const CLOUD_ASSET: u32 = 825024811;
const CLOUD_MIN_HOLD: f32 = 1.2;
const CLOUD_MAX_HOLD: f32 = 3.2;
const CLOUD_HEIGHT: f32 = 2.8;
const AMNESIA_DURATION: f32 = 2.5;
const PAUSE_DURATION: f64 = 1.2;
const CLOUD_DESTROY_TIME: f32 = 15.;
const AMNESIA_VISION: usize = 1;
const INVIGORATED: usize = 20;
const CREATE_SOUND: &str =
    "System.Void PlayerRoles.PlayableScps.Scp939.Scp939AmnesticCloudInstance::RpcPlayCreateSound()";
const SPAWNING: u8 = 0;
const CREATED: u8 = 1;
const DESTROYED: u8 = 2;
// MimicPointController (MaxDistance 30) and EnvironmentalMimicry (_activationCooldown 1.5).
const MIMIC_DISTANCE: f32 = 30.;
const PLACED_BY_USER: u8 = 25;
const REMOVED_BY_USER: u8 = 26;
const DESTROYED_BY_DISTANCE: u8 = 27;
const ENVIRONMENTAL_COOLDOWN: f64 = 1.5;
// MimicryRecorder.AssistDuration.
const ASSIST_DURATION: f64 = 5.;

fn curve(keys: &[(f32, f32, f32)]) -> Curve {
    keys.iter().map(|&(t, v, s)| (t, v, Some(s), Some(s))).collect()
}
fn range_over_hold(t: f32) -> f32 {
    evaluate(
        &curve(&[
            (-0.015350342, 0., 3.8388412),
            (1., 3.0261688, 2.243969),
            (4., 7.2, 0.6300027),
        ]),
        t,
    )
}
fn duration_over_hold(t: f32) -> f32 {
    evaluate(&curve(&[(2., 40., 4.5975137), (4., 60., 0.92736)]), t)
}
fn lunge_jump_speed(pitch: f32) -> f32 {
    evaluate(&curve(&[(-13., 4.5, 0.13043478), (10., 7.5, 0.13043478)]), pitch)
}
fn lunge_forward_speed(pitch: f32) -> f32 {
    evaluate(
        &[
            (-13., 15., Some(-0.12773569), Some(-0.12773569)),
            (10., 12., Some(-0.13306877), Some(-0.13306877)),
        ],
        pitch,
    )
}
/// Mathf.DeltaAngle.
fn delta_angle(a: f32, b: f32) -> f32 {
    let d = (b - a).rem_euclid(360.);
    if d > 180. {
        d - 360.
    } else {
        d
    }
}

pub(super) struct Dog {
    base_speeds: [f32; 5],
    // Focus.
    pub(super) state: f32,
    target: bool,
    freeze_rot: f32,
    waypoint: u8,
    frozen_at: f64,
    send: AbilityCooldown,
    // Claw.
    claw: TolerantAbilityCooldown,
    claw_triggered: bool,
    claw_result: u8,
    // Lunge.
    pub(super) lunge: u8,
    trigger_y: f32,
    airborne: bool,
    pitch: f32,
    // Amnestic cloud ability.
    pub(super) cloud_target: bool,
    cloud_since: f64,
    pub(super) cloud_cd: AbilityCooldown,
    send_duration: f32,
    // Mimicry.
    mimic_active: bool,
    mimic_pos: [f32; 3],
    mimic_msg: u8,
    env_option: u8,
    env_cd: AbilityCooldown,
    recent: Vec<(u32, f64)>,
    sent: Vec<u32>,
    confirmations: Vec<u32>,
    sync_mute: bool,
    sync_player: Option<u32>,
    /// SurfaceRippleTrigger and PickupRippleTrigger state.
    pub(super) ripples: super::ripples::Ripples,
}

impl Dog {
    fn new(base_speeds: [f32; 5]) -> Self {
        Self {
            base_speeds,
            state: 0.,
            target: false,
            freeze_rot: 0.,
            waypoint: 0,
            frozen_at: 0.,
            send: AbilityCooldown::default(),
            claw: TolerantAbilityCooldown::default(),
            claw_triggered: false,
            claw_result: 0,
            lunge: LUNGE_NONE,
            trigger_y: 0.,
            airborne: false,
            pitch: 0.,
            cloud_target: false,
            cloud_since: 0.,
            cloud_cd: AbilityCooldown::default(),
            send_duration: 0.,
            mimic_active: false,
            mimic_pos: [0.; 3],
            mimic_msg: 0,
            env_option: 0,
            env_cd: AbilityCooldown::default(),
            recent: Vec::new(),
            sent: Vec::new(),
            confirmations: Vec::new(),
            sync_mute: false,
            sync_player: None,
            ripples: Default::default(),
        }
    }
    /// Scp939FocusAbility.TargetState getter.
    fn target_state(&self) -> bool {
        self.target || self.lunge == LUNGE_TRIGGERED
    }
}

/// Scp939AmnesticCloudInstance server state.
pub(crate) struct Cloud {
    owner: u32,
    source: [f32; 3],
    max_distance: f32,
    duration: f32,
    elapsed: f32,
    last_hold: f32,
    destroy_time: f32,
    affected: Vec<u32>,
    overall: AbilityCooldown,
    individual: Vec<(u32, AbilityCooldown)>,
}

impl Cloud {
    pub(crate) fn place(&self) -> ([f32; 3], u32) {
        (self.source, self.owner)
    }
}

/// The four Scp939AmnesticCloudInstance SyncVars.
struct CloudSync {
    hold: u8,
    state: u8,
    owner: u32,
    pos: SpawnPoint,
}
impl Behaviour for CloudSync {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        sync::write_sync_vars(w, initial, 15, dirty, |i, w| {
            match i {
                0 => w.write_u8(self.hold),
                1 => w.write_u8(self.state),
                2 => w.write_u32(self.owner),
                _ => self.pos.write_position(w),
            }
            Ok(())
        })
    }
}

const FOCUS: &str = "Scp939FocusAbility";
const CLAW: &str = "Scp939ClawAbility";
const LUNGE: &str = "Scp939LungeAbility";
pub(super) const CLOUD: &str = "Scp939AmnesticCloudAbility";
const RECORDER: &str = "MimicryRecorder";
const TRANSMITTER: &str = "MimicryTransmitter";
const ENVIRONMENTAL: &str = "EnvironmentalMimicry";
const MIMIC_POINT: &str = "MimicPointController";

impl World {
    pub(crate) fn scp939_role_change(&mut self, id: u32, role: Role) {
        if self.movement.dogs.remove(&id).is_some() {
            if let Some(effects) = self.get::<PlayerEffectsController>(id, 2) {
                if effects.values[SOUNDTRACK_MUTE] != 0 {
                    self.edit::<PlayerEffectsController>(id, 2, 1).change(SOUNDTRACK_MUTE, 0);
                }
            }
        }
        if role != Role::Scp939 {
            return;
        }
        if let Some(m) = self.movement.motors.get(&id) {
            self.movement.dogs.insert(id, Dog::new(m.speeds));
            // Scp939BreathController.SpawnObject.
            self.stats_mut(id)
                .change_stamina_mode(crate::stats::SyncMode::Public, Role::Scp939);
        }
    }

    fn write_939(&self, id: u32, class: &str, w: &mut NetworkWriter) {
        let Some(d) = self.movement.dogs.get(&id) else {
            return;
        };
        match class {
            FOCUS => {
                let mut value = (d.freeze_rot * 64.).round_ties_even() as i32 + 1;
                if !d.target {
                    value = -value;
                }
                w.write_i16(value as i16);
                w.write_u8(d.waypoint);
            }
            CLAW if !d.claw_triggered => w.write_u8(d.claw_result),
            LUNGE => w.write_u8(d.lunge),
            CLOUD => {
                w.write_bool(d.cloud_target);
                if !d.cloud_target {
                    d.cloud_cd.write(w);
                    w.write_f32(d.send_duration);
                }
            }
            RECORDER => {
                w.write_bool(d.sync_mute);
                write_hub(self, w, d.sync_player);
            }
            ENVIRONMENTAL => {
                w.write_u8(d.env_option);
                d.env_cd.write(w);
                w.write_i32(crate::unity_random::stream().int(i32::MIN, i32::MAX));
            }
            MIMIC_POINT => {
                w.write_u8(d.mimic_msg);
                if d.mimic_active {
                    self.write_relative_position(w, d.mimic_pos);
                }
            }
            _ => {}
        }
    }

    fn sync_939(&self, srv: &mut Server, id: u32, class: &str, to: Recipients) {
        self.server_send_rpc(srv, id, class, to, |w| self.write_939(id, class, w));
    }

    pub(super) fn disclose_939(&self, srv: &mut Server, id: u32, class: &str, to: Recipients) {
        self.sync_939(srv, id, class, to);
    }

    /// Scp939LungeAbility.State setter.
    fn set_lunge(&mut self, srv: &mut Server, id: u32, state: u8) {
        let pitch = self
            .movement
            .motors
            .get(&id)
            .map_or(0., |m| f32::from(m.look[1]) / 65535. * 176. - 88.);
        let d = self.movement.dogs.get_mut(&id).unwrap();
        if d.lunge == state {
            return;
        }
        d.lunge = state;
        d.pitch = pitch;
        if state != LUNGE_NONE {
            // Scp939FocusAbility subscriber: any lunge state drops the focus.
            self.set_focus_target(srv, id, false);
        }
        if state == LUNGE_LAND_HIT {
            self.pause_clouds(id);
        }
        self.sync_939(srv, id, LUNGE, Recipients::Ready);
        if state != LUNGE_NONE {
            let state = LungeState::from_index(state.into()).unwrap_or_default();
            tell!(self, srv, Scp939Lunged { player: Player(id), state });
        }
    }

    /// Scp939FocusAbility.TargetState setter.
    fn set_focus_target(&mut self, srv: &mut Server, id: u32, value: bool) {
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let yaw = self.movement.motors.get(&id).map_or(0., |m| m.yaw(&self.layout));
        let point = self.layout.relative(position, 0.).unwrap_or_default();
        let relative = self.layout.relative_yaw(point.waypoint, yaw).rem_euclid(360.);
        let now = srv.local_time();
        let d = self.movement.dogs.get_mut(&id).unwrap();
        if d.target == value {
            return;
        }
        if value && d.state == 0. {
            d.waypoint = point.waypoint;
            d.freeze_rot = relative;
            d.frozen_at = now;
        }
        d.target = value;
        d.send.clear();
        d.send.next_use = 0.;
        tell!(self, srv, Scp939Focused { player: Player(id), focused: value });
    }

    /// Scp939Model.LateUpdate: the model keeps the frozen rotation in focus.
    pub(super) fn dog_model_yaw(&self, id: u32) -> Option<f32> {
        let m = self.movement.motors.get(&id).filter(|m| m.effects.focus > 0.)?;
        let hub = m.yaw(&self.layout);
        let frozen = self.frozen_rotation(self.movement.dogs.get(&id)?);
        let turn = delta_angle(hub, frozen) * (m.effects.focus * 3.).min(1.);
        Some((hub + turn).to_radians())
    }

    pub(super) fn frozen_rotation(&self, d: &Dog) -> f32 {
        self.layout.world_yaw(d.waypoint, d.freeze_rot).rem_euclid(360.)
    }

    /// Scp939FocusAbility.AngularDeviation.
    fn angular_deviation(&self, id: u32) -> f32 {
        let (Some(d), Some(m)) = (self.movement.dogs.get(&id), self.movement.motors.get(&id)) else {
            return 0.;
        };
        if d.state <= 0. {
            return 0.;
        }
        delta_angle(self.frozen_rotation(d), m.yaw(&self.layout))
    }

    /// Per-frame Scp939FocusAbility, Scp939LungeAbility and Scp939Motor logic.
    pub(super) fn tick_939(&mut self, srv: &mut Server, id: u32, dt: f32) {
        if !self.movement.dogs.contains_key(&id) {
            return;
        }
        let now = srv.local_time();
        // Scp939FocusAbility.Update.
        let d = self.movement.dogs.get_mut(&id).unwrap();
        let step = dt * if d.target_state() { FOCUS_TRANSITION } else { -FOCUS_TRANSITION };
        let before = d.state;
        d.state = (d.state + step).clamp(0., 1.);
        if d.state != before && d.state <= 0. {
            // Scp939LungeAbility.OnFocusStateChanged.
            self.set_lunge(srv, id, LUNGE_NONE);
        }
        let grounded = self.movement.motors.get(&id).is_some_and(|m| m.grounded);
        let d = &self.movement.dogs[&id];
        let wants = grounded
            && self.key_held(id, "Scp939FocusKeySync")
            && d.claw.base.is_ready(now)
            && (d.target || d.state == 0.);
        self.set_focus_target(srv, id, wants);
        let target = self.movement.dogs[&id].target_state();
        let mute = u8::from(target);
        if self
            .get::<PlayerEffectsController>(id, 2)
            .is_some_and(|e| e.values[SOUNDTRACK_MUTE] != mute)
        {
            self.edit::<PlayerEffectsController>(id, 2, 1).change(SOUNDTRACK_MUTE, mute);
        }
        // UpdateRelativeRotation.
        if target {
            let position = srv.identity(id).map_or([0.; 3], |i| i.position);
            let waypoint = self.layout.relative(position, 0.).map_or(0, |p| p.waypoint);
            let d = &self.movement.dogs[&id];
            if waypoint != d.waypoint {
                let world = self.frozen_rotation(d);
                let relative = self.layout.relative_yaw(waypoint, world).rem_euclid(360.);
                let d = self.movement.dogs.get_mut(&id).unwrap();
                d.freeze_rot = relative;
                d.waypoint = waypoint;
                d.send.next_use = 0.;
            }
        }
        if self.movement.dogs[&id].send.is_ready(now) {
            self.sync_939(srv, id, FOCUS, Recipients::Ready);
            self.movement.dogs.get_mut(&id).unwrap().send.trigger(now, FOCUS_RESEND);
        }
        // Scp939LungeAbility.OnGrounded.
        let y = srv.identity(id).map_or(0., |i| i.position[1]);
        let d = self.movement.dogs.get_mut(&id).unwrap();
        if d.lunge == LUNGE_TRIGGERED {
            if !grounded {
                d.airborne = true;
            } else if d.airborne {
                d.airborne = false;
                let harsh = y < d.trigger_y - HARSH_LANDING;
                self.set_lunge(srv, id, if harsh { LUNGE_LAND_HARSH } else { LUNGE_LAND_REGULAR });
            }
        }
        // Scp939Motor.UpdateGrounded: a jump while ready triggers the lunge.
        let deviation = self.angular_deviation(id);
        let jump = self.movement.motors.get(&id).is_some_and(|m| m.jump);
        let d = &self.movement.dogs[&id];
        let ready = d.state == 1. && d.lunge == LUNGE_NONE && deviation.abs() < LUNGE_ANGLE;
        if grounded && jump && ready && allowed!(self, srv, Scp939Lunging { player: Player(id) }) {
            self.movement.dogs.get_mut(&id).unwrap().trigger_y = y;
            self.set_lunge(srv, id, LUNGE_TRIGGERED);
            self.movement.dogs.get_mut(&id).unwrap().airborne = false;
        }
        // Scp939Motor.Speed and the jump speed override.
        let d = &self.movement.dogs[&id];
        let lunging = d.lunge == LUNGE_TRIGGERED;
        let factor = {
            let mut num = d.state;
            if d.target_state() {
                if ((now - d.frozen_at) as f32) > FOCUS_TIME_TOLERANCE {
                    num = 1.;
                } else {
                    num -= FOCUS_TOLERANCE_OFFSET;
                }
            }
            (1. - num).clamp(0., 1.)
        };
        let (base, pitch, state, cloud) = (d.base_speeds, d.pitch, d.state, d.cloud_target);
        if let Some(m) = self.movement.motors.get_mut(&id) {
            for i in 1..4 {
                m.speeds[i] = if lunging {
                    lunge_forward_speed(pitch)
                } else {
                    base[i] * factor
                };
            }
            m.speeds[4] = if lunging {
                lunge_jump_speed(pitch)
            } else if state > 0. || cloud {
                0.
            } else {
                base[4]
            };
            m.effects.focus = state;
        }
    }

    /// The damage plugins let SCP-939 do.
    fn dog_attack(&mut self, srv: &mut Server, id: u32, target: u32, amount: f32) -> Option<f32> {
        ask!(self, srv, Scp939Attacking { player: Player(id), target: Player(target), amount })
            .map(|asked| crate::plugins::finite(asked.amount))
    }
    fn dog_attacked(&mut self, srv: &mut Server, id: u32, target: u32, amount: f32) {
        tell!(self, srv, Scp939Attacked { player: Player(id), target: Player(target), amount });
    }

    /// Scp939ClawAbility.ServerProcessCmd (ScpAttackAbilityBase).
    fn claw_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        if self.movement.dogs[&id].state != 0. {
            return;
        }
        let Ok(wp) = r.read_u8() else {
            return;
        };
        if wp == 0 {
            self.movement.dogs.get_mut(&id).unwrap().claw_triggered = true;
            self.animation_cue(super::bodies::Cue::Trigger(id, "Claw"));
            self.sync_939(srv, id, CLAW, Recipients::Ready);
            return;
        }
        let now = srv.local_time();
        if !self.movement.dogs[&id].claw.tolerant_is_ready(now) {
            return;
        }
        self.movement.dogs.get_mut(&id).unwrap().claw_triggered = false;
        let Some(attack) = self.read_melee(srv, id, r, wp, true) else {
            return;
        };
        let mut detected = Vec::new();
        for other in self.hub_ids() {
            if !self
                .current_role(other)
                .is_some_and(|r| is_enemy(Team::Scps, r.role.team()))
            {
                continue;
            }
            if let Some(score) = attack.score(self, srv, other, CLAW_OFFSET, CLAW_RADIUS) {
                detected.push((score, other));
            }
        }
        let primary = detected
            .iter()
            .copied()
            .reduce(|best, x| if x.0 >= best.0 { x } else { best })
            .map(|(_, id)| id);
        let others = detected.len().saturating_sub(1) as f32;
        let mut result = attack.strike_windows(self, srv, id, CLAW_OFFSET, CLAW_RADIUS, CLAW_DAMAGE);
        for (_, target) in detected {
            let damage = if Some(target) == primary {
                CLAW_DAMAGE
            } else {
                CLAW_DAMAGE / others
            };
            let Some(damage) = self.dog_attack(srv, id, target, damage) else {
                continue;
            };
            result |= 8;
            let kind = Kind::Scp939 {
                kind: 14,
                rotation: 0,
                hit: SpawnPoint::default(),
            };
            if self.deal_damage(srv, target, DamageHandler::new(kind, damage, self.footprint(id))) {
                result &= !8;
                result |= 2;
                if self.is_dead(target) {
                    result |= 4;
                }
                self.dog_attacked(srv, id, target, damage);
            }
        }
        let d = self.movement.dogs.get_mut(&id).unwrap();
        d.claw_result = result;
        d.claw.trigger(now, CLAW_COOLDOWN);
        self.sync_939(srv, id, CLAW, Recipients::Ready);
        // Scp939AmnesticCloudInstance.OnAttacked.
        if result != 0 && result & 8 == 0 {
            self.pause_clouds(id);
        }
    }

    #[cfg(test)]
    pub(crate) fn force_lunge(&mut self, id: u32) {
        self.movement.dogs.get_mut(&id).unwrap().lunge = LUNGE_TRIGGERED;
    }
    pub(crate) fn lunging(&self, id: u32) -> bool {
        self.movement.dogs.get(&id).is_some_and(|d| d.lunge == LUNGE_TRIGGERED)
    }

    /// Scp939LungeAbility.IsReady.
    pub(super) fn lunge_ready(&self, id: u32) -> bool {
        self.movement.dogs.get(&id).is_some_and(|d| d.state == 1. && d.lunge == LUNGE_NONE)
            && self.angular_deviation(id).abs() < LUNGE_ANGLE
    }
    /// Scp939LungeAbility.ServerProcessCmd.
    fn lunge_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        if self.movement.dogs[&id].lunge != LUNGE_TRIGGERED {
            return;
        }
        let Some(own_claim) = self.read_position(r) else {
            return;
        };
        let Ok(Some(target)) = self.read_hub(r) else {
            return;
        };
        let Some(target_claim) = self.read_position(r) else {
            return;
        };
        if !self
            .current_role(target)
            .is_some_and(|r| is_enemy(Team::Scps, r.role.team()))
            || !self.movement.active(target)
        {
            return;
        }
        let Some(target_pos) = self.backtracked_position(srv, target, target_claim, 0.4, 0., true)
        else {
            return;
        };
        let target_pos = Vector::from(target_pos);
        let Some(near) = self.backtracked_position(srv, id, target_pos.into(), 0.4, 0., true) else {
            return;
        };
        let v = target_pos - Vector::from(near);
        if v.x * v.x + v.z * v.z > OVERALL_TOLERANCE * OVERALL_TOLERANCE
            || v.y > OVERALL_TOLERANCE
            || v.y < -BOTTOM_TOLERANCE
        {
            return;
        }
        let Some(position) = self.backtracked_position(srv, id, own_claim, 0.4, 0., true) else {
            return;
        };
        let position = Vector::from(position);
        let rotation = self.movement.motors.get(&id).map_or(0, |m| {
            (255. * m.yaw(&self.layout).rem_euclid(360.) / 360.) as u8
        });
        let mut hit = false;
        if !self
            .layout
            .scene
            .obstructed(position.into(), target_pos.into(), geometry::ATTACK)
        {
            let kind = Kind::Scp939 {
                kind: 15,
                rotation,
                hit: SpawnPoint::default(),
            };
            if let Some(damage) = self.dog_attack(srv, id, target, LUNGE_DAMAGE) {
                hit = self.deal_damage(srv, target, DamageHandler::new(kind, damage, self.footprint(id)));
                if hit {
                    self.dog_attacked(srv, id, target, damage);
                }
            }
        }
        let center = Vector::new(position.x, target_pos.y, position.z);
        let own_point = self
            .layout
            .relative(srv.identity(id).map_or([0.; 3], |i| i.position), 0.)
            .unwrap_or_default();
        let mut size = if hit { 1. } else { 0. };
        for other in self.hub_ids() {
            if other == target
                || !self.movement.active(other)
                || !self
                    .current_role(other)
                    .is_some_and(|r| is_enemy(Team::Scps, r.role.team()))
            {
                continue;
            }
            let Some(p) = srv.identity(other).map(|i| Vector::from(i.position)) else {
                continue;
            };
            if (p - center).norm_squared() > SECONDARY_RANGE_SQR {
                continue;
            }
            // The stock handler aborts the whole command here.
            if self.layout.scene.obstructed(p.into(), position.into(), geometry::ATTACK) {
                return;
            }
            let kind = Kind::Scp939 {
                kind: 16,
                rotation: 0,
                hit: own_point,
            };
            let Some(damage) = self.dog_attack(srv, id, other, SECONDARY_DAMAGE) else {
                continue;
            };
            if self.deal_damage(srv, other, DamageHandler::new(kind, damage, self.footprint(id))) {
                hit = true;
                size = f32::max(size, 0.6);
                self.dog_attacked(srv, id, other, damage);
            }
        }
        if hit {
            self.sized_hitmarker(srv, id, size, true);
        }
        self.set_lunge(srv, id, LUNGE_LAND_HIT);
    }

    /// Scp939AmnesticCloudAbility.ServerProcessCmd.
    fn cloud_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(flag) = r.read_bool() else {
            return;
        };
        let now = srv.local_time();
        let d = self.movement.dogs.get_mut(&id).unwrap();
        let changed = flag != d.cloud_target;
        if flag {
            let (ready, started) = (d.cloud_cd.is_ready(now), d.cloud_target);
            if ready && (started || allowed!(self, srv, Scp939PlacingCloud { player: Player(id) })) {
                let d = self.movement.dogs.get_mut(&id).unwrap();
                if !started {
                    d.cloud_target = true;
                    d.cloud_since = now;
                    self.spawn_cloud(srv, id);
                }
                self.movement
                    .dogs
                    .get_mut(&id)
                    .unwrap()
                    .cloud_cd
                    .trigger(now, CLOUD_FAILED_COOLDOWN);
            }
        } else {
            d.cloud_target = false;
        }
        let to = if changed { Recipients::Ready } else { Recipients::Owner };
        self.sync_939(srv, id, CLOUD, to);
    }

    fn spawn_cloud(&mut self, srv: &mut Server, owner: u32) -> Option<u32> {
        let (meta, _) = crate::death::prefab_meta(CLOUD_ASSET)?;
        let camera = self.camera(srv, owner)?;
        let pos = self.layout.relative(camera.into(), 0.).unwrap_or_default();
        self.layout.pending = Some(vec![Component::new(CloudSync {
            hold: 0,
            state: SPAWNING,
            owner,
            pos,
        })]);
        let identity = Identity::new(CLOUD_ASSET, 0, meta)
            .with_transform([0.; 3], [0., 0., 0., 1.])
            .named("Amnestic Cloud Hazard(Clone)");
        let net = srv.spawn(identity, None, self);
        self.hazards.clouds.insert(
            net,
            Cloud {
                owner,
                source: camera.into(),
                max_distance: 0.,
                duration: 0.,
                elapsed: 0.,
                last_hold: 0.,
                destroy_time: CLOUD_DESTROY_TIME,
                affected: Vec::new(),
                overall: AbilityCooldown::default(),
                individual: Vec::new(),
            },
        );
        Some(net)
    }

    fn cloud_state(&self, net: u32) -> u8 {
        self.get::<CloudSync>(net, 0).map_or(DESTROYED, |s| s.state)
    }

    /// Scp939AmnesticCloudInstance.ServerDestroy.
    pub(crate) fn destroy_cloud(&mut self, net: u32) {
        let left = self.hazards.clouds.get_mut(&net).map(|c| std::mem::take(&mut c.affected));
        for id in left.unwrap_or_default() {
            self.tell_left_hazard(net, id);
        }
        if self.cloud_state(net) != DESTROYED {
            self.edit::<CloudSync>(net, 0, 2).state = DESTROYED;
        }
    }

    /// Scp939AmnesticCloudInstance.PauseAll for every cloud of the owner.
    fn pause_clouds(&mut self, owner: u32) {
        let nets: Vec<u32> = self
            .hazards
            .clouds
            .iter()
            .filter(|(_, c)| c.owner == owner)
            .map(|(&n, _)| n)
            .collect();
        for net in nets {
            let affected = self.hazards.clouds[&net].affected.clone();
            // PauseAll returns early when an affected hub lacks the effect; every hub has it.
            for id in affected {
                if self
                    .get::<PlayerEffectsController>(id, 2)
                    .is_some_and(|e| e.values[AMNESIA_VISION] != 0)
                {
                    self.edit::<PlayerEffectsController>(id, 2, 1).change(AMNESIA_VISION, 0);
                }
            }
            // AbilityCooldown.Trigger uses NetworkTime; the caller has no Server.
            let c = self.hazards.clouds.get_mut(&net).unwrap();
            c.overall.next_use = f64::INFINITY;
            c.overall.initial = -PAUSE_DURATION;
        }
    }

    /// Scp939AmnesticCloudInstance.OnAnyPlayerDamaged.
    pub(crate) fn clouds_owner_damaged(&mut self, srv: &Server, victim: u32, attacker: Option<u32>) {
        let Some(attacker) = attacker else {
            return;
        };
        let now = srv.local_time();
        for c in self.hazards.clouds.values_mut() {
            if c.owner != victim {
                continue;
            }
            let mut cd = AbilityCooldown::default();
            cd.trigger(now, PAUSE_DURATION);
            c.individual.retain(|(id, _)| *id != attacker);
            c.individual.push((attacker, cd));
        }
        let affected = self
            .hazards
            .clouds
            .values()
            .any(|c| c.owner == victim && c.affected.contains(&attacker));
        if affected
            && self
                .get::<PlayerEffectsController>(attacker, 2)
                .is_some_and(|e| e.values[AMNESIA_VISION] != 0)
        {
            self.edit::<PlayerEffectsController>(attacker, 2, 1).change(AMNESIA_VISION, 0);
        }
    }

    pub(crate) fn clouds_role_changed(&mut self, id: u32) {
        let mut left = Vec::new();
        for (&net, c) in &mut self.hazards.clouds {
            if c.affected.contains(&id) {
                c.affected.retain(|&v| v != id);
                left.push(net);
            }
        }
        for net in left {
            self.tell_left_hazard(net, id);
        }
    }

    /// Scp939AmnesticCloudInstance.Update on the server.
    pub(crate) fn update_clouds(&mut self, srv: &mut Server, ids: &[u32], dt: f32) {
        let now = srv.local_time();
        let nets: Vec<u32> = self.hazards.clouds.keys().copied().collect();
        for net in nets {
            // Pauses started without a clock begin now.
            let c = self.hazards.clouds.get_mut(&net).unwrap();
            if c.overall.next_use == f64::INFINITY {
                c.overall.trigger(now, -c.overall.initial);
            }
            let owner = c.owner;
            // EnvironmentalHazard.UpdateTargets.
            let (source, range) = (c.source, c.max_distance);
            for &hub in ids {
                if !self.movement.active(hub) {
                    continue;
                }
                let Some(pos) = srv.identity(hub).map(|i| i.position) else {
                    continue;
                };
                let inside = (pos[1] - source[1]).abs() <= CLOUD_HEIGHT
                    && (pos[0] - source[0]).powi(2) + (pos[2] - source[2]).powi(2) <= range * range;
                let known = self.hazards.clouds[&net].affected.contains(&hub);
                if inside && !known {
                    let role = self.current_role(hub).map(|r| r.role);
                    let eligible = role.is_some_and(|r| {
                        is_enemy(Team::Scps, r.team()) && !super::visibility::flamingo(r)
                    });
                    let (player, hazard) = (Player(hub), Hazard(net));
                    if eligible
                        && self.cloud_state(net) != DESTROYED
                        && allowed!(self, srv, PlayerEnteringHazard { player, hazard })
                    {
                        self.hazards.clouds.get_mut(&net).unwrap().affected.push(hub);
                        tell!(self, srv, PlayerEnteredHazard { player, hazard });
                    }
                } else if inside {
                    self.cloud_stay(srv, net, hub, now);
                } else if known {
                    self.hazards.clouds.get_mut(&net).unwrap().affected.retain(|&v| v != hub);
                    self.tell_left_hazard(net, hub);
                }
            }
            match self.cloud_state(net) {
                SPAWNING => self.cloud_spawning(srv, net, owner, now),
                CREATED => {
                    let c = self.hazards.clouds.get_mut(&net).unwrap();
                    if c.elapsed > c.duration {
                        self.destroy_cloud(net);
                    } else {
                        c.elapsed += dt;
                    }
                }
                _ => {
                    let c = self.hazards.clouds.get_mut(&net).unwrap();
                    c.destroy_time -= dt;
                    if c.destroy_time <= 0. {
                        self.hazards.clouds.remove(&net);
                        srv.destroy(net, self);
                    }
                }
            }
        }
    }

    fn cloud_stay(&mut self, srv: &Server, net: u32, hub: u32, now: f64) {
        let c = &self.hazards.clouds[&net];
        let ready = c.overall.is_ready(now)
            && c
                .individual
                .iter()
                .find(|(id, _)| *id == hub)
                .is_none_or(|(_, cd)| cd.is_ready(now));
        let _ = srv;
        if self.cloud_state(net) != CREATED || !ready {
            return;
        }
        let Some(effects) = self.get::<PlayerEffectsController>(hub, 2) else {
            return;
        };
        if effects.values[INVIGORATED] != 0 {
            return;
        }
        let intensity = effects.values[AMNESIA_VISION].max(1);
        self.edit::<PlayerEffectsController>(hub, 2, 1)
            .timed_state(AMNESIA_VISION, intensity, AMNESIA_DURATION);
    }

    /// Scp939AmnesticCloudInstance.ServerUpdateSpawning.
    fn cloud_spawning(&mut self, srv: &mut Server, net: u32, owner: u32, now: f64) {
        let alive = self.movement.dogs.contains_key(&owner);
        let Some(camera) = self.camera(srv, owner).filter(|_| alive) else {
            self.destroy_cloud(net);
            return;
        };
        let point = self.layout.relative(camera.into(), 0.).unwrap_or_default();
        self.hazards.clouds.get_mut(&net).unwrap().source = camera.into();
        if self.get::<CloudSync>(net, 0).is_some_and(|s| s.pos != point) {
            self.edit::<CloudSync>(net, 0, 8).pos = point;
        }
        let d = &self.movement.dogs[&owner];
        if d.cloud_target {
            let hold = (now - d.cloud_since) as f32;
            self.hazards.clouds.get_mut(&net).unwrap().last_hold = hold;
            let byte = ((hold / CLOUD_MAX_HOLD).clamp(0., 1.) * 255.).round_ties_even() as u8;
            if self.get::<CloudSync>(net, 0).is_some_and(|s| s.hold != byte) {
                self.edit::<CloudSync>(net, 0, 1).hold = byte;
            }
            if hold < CLOUD_MAX_HOLD {
                return;
            }
        }
        let last = self.hazards.clouds[&net].last_hold;
        let d = self.movement.dogs.get_mut(&owner).unwrap();
        if last < CLOUD_MIN_HOLD && !d.cloud_cd.is_ready(now) {
            // ServerFailPlacement.
            d.send_duration = -128.;
            d.cloud_cd.trigger(now, CLOUD_FAILED_COOLDOWN);
            self.sync_939(srv, owner, CLOUD, Recipients::Ready);
            self.destroy_cloud(net);
            return;
        }
        let duration = duration_over_hold(last);
        // ServerConfirmPlacement.
        d.send_duration = duration;
        d.cloud_cd.trigger(now, CLOUD_PLACED_COOLDOWN);
        self.animation_cue(super::bodies::Cue::Trigger(owner, "AmnesticCreated"));
        self.sync_939(srv, owner, CLOUD, Recipients::Ready);
        let c = self.hazards.clouds.get_mut(&net).unwrap();
        c.duration = duration;
        c.max_distance = range_over_hold(last);
        self.edit::<CloudSync>(net, 0, 2).state = CREATED;
        srv.send_rpc(net, 0, function_hash(CREATE_SOUND), &[], RELIABLE, true);
        tell!(self, srv, Scp939PlacedCloud { player: Player(owner), hazard: Hazard(net) });
    }

    /// MimicPointController per-frame distance check.
    pub(super) fn tick_mimic_point(&mut self, srv: &mut Server, id: u32) {
        let Some(d) = self.movement.dogs.get(&id) else {
            return;
        };
        if !d.mimic_active {
            return;
        }
        let Some(pos) = srv.identity(id).map(|i| Vector::from(i.position)) else {
            return;
        };
        if (pos - Vector::from(d.mimic_pos)).norm() >= MIMIC_DISTANCE {
            self.movement.dogs.get_mut(&id).unwrap().mimic_msg = DESTROYED_BY_DISTANCE;
            self.sync_939(srv, id, MIMIC_POINT, Recipients::Ready);
        }
    }

    /// MimicryRecorder (ScpKillAssistTracker) OnAnyPlayerDamaged.
    pub(crate) fn recorders_damaged(&mut self, srv: &Server, victim: u32, h: &DamageHandler) {
        let recordable = self.can_be_recorded(victim);
        let now = srv.local_time();
        let pocket = matches!(&h.kind, Kind::Universal(t) if *t == translations::POCKET_DECAY);
        for (&dog, d) in self.movement.dogs.iter_mut() {
            d.recent.retain(|(_, t)| now - t <= ASSIST_DURATION);
            let recent = d.recent.iter().any(|(v, _)| *v == victim);
            let valid = (recent && pocket)
                || (h.kind.has_attacker() && !h.friendly_fire && h.attacker.hub == Some(dog));
            if recordable && valid {
                d.recent.retain(|(v, _)| *v != victim);
                d.recent.push((victim, now));
            }
        }
    }

    /// ScpKillAssistTracker.WasKilledByScp: a tesla counts in a room SCP-079 interacted with.
    pub(super) fn killed_by_scp(&self, srv: &Server, victim: u32, h: &DamageHandler) -> bool {
        if h.kind.has_attacker() {
            return h.attacker.role.team() == Team::Scps;
        }
        let tesla = matches!(h.kind, Kind::Tesla { .. })
            && srv
                .identity(victim)
                .is_some_and(|p| self.room_interactions(p.position, srv.local_time()));
        tesla || matches!(&h.kind, Kind::Universal(t) if *t == translations::POCKET_DECAY)
    }

    /// MimicryRecorder OnAnyPlayerDied (OnKillAssist).
    pub(crate) fn recorders_died(&mut self, srv: &mut Server, victim: u32, h: &DamageHandler) {
        let now = srv.local_time();
        let by_scp = self.killed_by_scp(srv, victim, h);
        let dogs: Vec<u32> = self.movement.dogs.keys().copied().collect();
        for dog in dogs {
            let d = self.movement.dogs.get_mut(&dog).unwrap();
            d.recent.retain(|(_, t)| now - t <= ASSIST_DURATION);
            if !by_scp || !d.recent.iter().any(|(v, _)| *v == victim) {
                continue;
            }
            d.sync_player = Some(victim);
            d.sync_mute = false;
            if !d.sent.contains(&victim) {
                d.sent.push(victim);
            }
            d.confirmations.retain(|&v| v != victim);
            self.sync_939(srv, dog, RECORDER, Recipients::Owner);
        }
    }

    /// MimicryRecorder.CanBeRecorded: not muted and privacy accepted.
    fn can_be_recorded(&self, id: u32) -> bool {
        self.sessions.get(&id).is_some_and(|s| {
            !s.mutes.blocks(false) && s.settings.privacy.is_some_and(|f| f & 7 == 7)
        })
    }

    pub(crate) fn scp939_input(&mut self, srv: &mut Server, id: u32, class: &str, r: &mut NetworkReader<'_>) {
        if !self.movement.dogs.contains_key(&id) {
            return;
        }
        match class {
            CLAW => self.claw_cmd(srv, id, r),
            LUNGE => self.lunge_cmd(srv, id, r),
            CLOUD => self.cloud_cmd(srv, id, r),
            "SurfaceRippleTrigger" => self.surface_ripple_cmd(id, r),
            MIMIC_POINT => {
                let pos = srv.identity(id).map_or([0.; 3], |i| i.position);
                let d = self.movement.dogs.get_mut(&id).unwrap();
                if d.mimic_active {
                    d.mimic_msg = REMOVED_BY_USER;
                    d.mimic_active = false;
                } else {
                    d.mimic_msg = PLACED_BY_USER;
                    d.mimic_pos = pos;
                    d.mimic_active = true;
                }
                self.sync_939(srv, id, MIMIC_POINT, Recipients::Ready);
            }
            ENVIRONMENTAL => {
                let now = srv.local_time();
                let d = self.movement.dogs.get_mut(&id).unwrap();
                if !d.env_cd.is_ready(now) {
                    return;
                }
                let Ok(option) = r.read_u8() else {
                    return;
                };
                d.env_option = option;
                d.env_cd.trigger(now, ENVIRONMENTAL_COOLDOWN);
                self.sync_939(srv, id, ENVIRONMENTAL, Recipients::Ready);
            }
            RECORDER => {
                let Ok(Some(hub)) = self.read_hub(r) else {
                    return;
                };
                let d = self.movement.dogs.get_mut(&id).unwrap();
                if d.sent.contains(&hub) && !d.confirmations.contains(&hub) {
                    d.confirmations.push(hub);
                    if let Some(conn) = self.sessions.get(&hub).map(|s| s.conn) {
                        self.sync_939(srv, id, RECORDER, Recipients::Conn(conn));
                    }
                }
            }
            TRANSMITTER => self.sync_939(srv, id, TRANSMITTER, Recipients::Ready),
            _ => {}
        }
    }
}

/// NetworkWriter.WriteReferenceHub: the RecyclablePlayerId, 0 for null.
pub(crate) fn write_hub(world: &World, w: &mut NetworkWriter, hub: Option<u32>) {
    use sl_mirror::WireWrite;
    let id = hub.and_then(|h| world.player_id(h)).unwrap_or(0);
    crate::state::PlayerId(id).write_to(w).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[test]
    fn curves_and_angles() {
        assert!((range_over_hold(1.) - 3.0261688).abs() < 1e-4);
        assert!((duration_over_hold(2.) - 40.).abs() < 1e-4);
        assert!((duration_over_hold(3.2) - 55.).abs() < 5.);
        assert!((lunge_jump_speed(-13.) - 4.5).abs() < 1e-4);
        assert!((lunge_forward_speed(10.) - 12.).abs() < 1e-4);
        assert_eq!(delta_angle(350., 10.), 20.);
        assert_eq!(delta_angle(10., 350.), -20.);
    }

    #[tokio::test]
    async fn focus_freezes_rotation_and_slows_the_motor() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::Scp939);
        let index = l.world.subroutine_index(Role::Scp939, "Scp939FocusKeySync").unwrap();
        l.world.process_subroutine(
            &mut l.server,
            a,
            crate::subroutines::Received {
                index,
                target: 0,
                role: Role::Scp939 as i8,
                payload: vec![1],
            },
        );
        l.world.movement.motors.get_mut(&a).unwrap().grounded = true;
        // The state moves toward the previous tick's target, so the key press
        // only takes effect on the next Update.
        l.world.tick_939(&mut l.server, a, 1.);
        assert_eq!(l.world.movement.dogs[&a].state, 0.);
        l.world.tick_939(&mut l.server, a, 1.);
        let d = &l.world.movement.dogs[&a];
        assert!(d.target);
        assert_eq!(d.state, 0.5);
        let walk = l.world.movement.motors[&a].speeds[2];
        assert!((walk - d.base_speeds[2] * (1. - (0.5 - 0.13))).abs() < 1e-4);
        assert_eq!(l.world.movement.motors[&a].speeds[4], 0.);
        let mute = l.world.get::<PlayerEffectsController>(a, 2).unwrap().values[SOUNDTRACK_MUTE];
        assert_eq!(mute, 1);
        // A jump while fully focused and aligned triggers the lunge.
        l.world.tick_939(&mut l.server, a, 1.);
        assert_eq!(l.world.movement.dogs[&a].state, 1.);
        l.world.movement.motors.get_mut(&a).unwrap().jump = true;
        l.world.tick_939(&mut l.server, a, 0.01);
        assert_eq!(l.world.movement.dogs[&a].lunge, LUNGE_TRIGGERED);
        assert!(!l.world.movement.dogs[&a].target);
        assert!(l.world.movement.motors[&a].speeds[2] > 10.);
    }

    #[tokio::test]
    async fn claw_damages_primary_target_and_reports_result() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::Scp939);
        l.set_role(b, Role::ClassD);
        let pos = l.server.identity(a).unwrap().position;
        let target = [pos[0], pos[1], pos[2] + 1.];
        l.world.override_position(&mut l.server, b, target);
        let mut w = NetworkWriter::new();
        let point = l.world.layout.relative(pos, 0.).unwrap();
        point.write_position(&mut w);
        // Identity low-precision quaternion: (0, 0, 0, 127).
        w.write_bytes(&[0, 0, 0, 127]);
        let mut r = NetworkReader::new(w.as_slice());
        let health = |l: &Lobby| l.world.stats(b).unwrap().cur(crate::stats::StatId::Health);
        let before = health(&l);
        l.world.scp939_input(&mut l.server, a, CLAW, &mut r);
        let camera = l.world.camera(&l.server, a).unwrap();
        if !l.world.layout.scene.obstructed(camera.into(), target, geometry::ATTACK) {
            assert!(health(&l) < before);
            assert_eq!(l.world.movement.dogs[&a].claw_result & 2, 2);
        }
        // The cooldown rejects an immediate second swing.
        let after = health(&l);
        let mut r = NetworkReader::new(w.as_slice());
        l.world.scp939_input(&mut l.server, a, CLAW, &mut r);
        assert_eq!(health(&l), after);
    }

    #[tokio::test]
    async fn cloud_fails_when_released_early_and_grows_when_held() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::Scp939);
        let ids = l.world.hub_ids();
        let mut press = NetworkReader::new(&[1]);
        l.world.scp939_input(&mut l.server, a, CLOUD, &mut press);
        assert_eq!(l.world.hazards.clouds.len(), 1);
        let net = *l.world.hazards.clouds.keys().next().unwrap();
        let mut release = NetworkReader::new(&[0]);
        l.world.scp939_input(&mut l.server, a, CLOUD, &mut release);
        l.world.update_clouds(&mut l.server, &ids, 0.1);
        assert_eq!(l.world.cloud_state(net), DESTROYED);
        assert_eq!(l.world.movement.dogs[&a].send_duration, -128.);
        // Held for the maximum time the cloud is created.
        l.world.movement.dogs.get_mut(&a).unwrap().cloud_cd = AbilityCooldown::default();
        let mut press = NetworkReader::new(&[1]);
        l.world.scp939_input(&mut l.server, a, CLOUD, &mut press);
        let net = *l.world.hazards.clouds.keys().last().unwrap();
        l.world.movement.dogs.get_mut(&a).unwrap().cloud_since -= 4.;
        l.world.update_clouds(&mut l.server, &ids, 0.1);
        assert_eq!(l.world.cloud_state(net), CREATED);
        assert_eq!(l.world.get::<CloudSync>(net, 0).unwrap().hold, 255);
        assert!(l.world.hazards.clouds[&net].max_distance > 7.);
    }

    #[tokio::test]
    async fn mimic_point_toggles_and_environmental_mimicry_cools_down() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::Scp939);
        let mut empty = NetworkReader::new(&[]);
        l.world.scp939_input(&mut l.server, a, MIMIC_POINT, &mut empty);
        assert!(l.world.movement.dogs[&a].mimic_active);
        assert_eq!(l.world.movement.dogs[&a].mimic_msg, PLACED_BY_USER);
        l.world.scp939_input(&mut l.server, a, MIMIC_POINT, &mut empty);
        assert!(!l.world.movement.dogs[&a].mimic_active);
        let mut option = NetworkReader::new(&[3]);
        l.world.scp939_input(&mut l.server, a, ENVIRONMENTAL, &mut option);
        assert_eq!(l.world.movement.dogs[&a].env_option, 3);
        let mut option = NetworkReader::new(&[5]);
        l.world.scp939_input(&mut l.server, a, ENVIRONMENTAL, &mut option);
        assert_eq!(l.world.movement.dogs[&a].env_option, 3);
    }
}
