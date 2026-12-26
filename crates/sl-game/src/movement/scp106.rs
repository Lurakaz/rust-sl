//! SCP-106 stalk, Hunter's Atlas, sinkhole transitions and the private
//! damage visibility list.
use super::{Motor, MovementEffect, PlayerId, Role, StatId, World};
use crate::{
    layout::doors::Kind,
    roles::is_enemy,
    state::PlayerEffectsController,
    subroutines::{InconsistentAbilityCooldown, Recipients},
};
use crate::templates::evaluate;
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{NetworkReader, NetworkWriter, WireWrite};
use sl_plugin::api::Player;

const STALK: &str = "Scp106StalkAbility";
const SINKHOLE: &str = "Scp106SinkholeController";
const VISIBILITY: &str = "Scp106StalkVisibilityController";
const ATLAS: &str = "Scp106HuntersAtlasAbility";

/// Scp106HuntersAtlasAbility constants.
mod atlas {
    pub const COST_PER_METER: f32 = 0.015;
    pub const BASE_COST_PER_USE: f32 = 0.15;
    pub const SYNC_ACCURACY: f32 = 50.;
    pub const HEIGHT_OFFSET: f32 = 0.2;
    pub const NORMAL_MULTIPLIER: f32 = 1.1;
    pub const GROUND_DETECTOR_HEIGHT: f32 = 2.;
    pub const MAX_RETAKE_RANGE: f32 = 15.;
    pub const HEIGHT_TOLERANCE: f32 = 100.;
    pub const DOOR_HEIGHT_TOLERANCE: f32 = 40.;
    /// SubmergeTime and EmergeTime overrides.
    pub const SUBMERGE_TIME: f32 = 2.;
    /// Scp106VigorAbilityBase defaults, used by Scp106StalkAbility.
    pub const STALK_SUBMERGE_TIME: f32 = 3.1;
    pub const EMERGE_TIME: f32 = 1.;
}

/// Scp106HuntersAtlasAbility._syncPos, _syncRoom and _estimatedCost while
/// _syncSubmerged is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct AtlasRequest {
    pub(super) target: [f32; 3],
    pub(super) room: usize,
    pub(super) cost: f32,
}

#[derive(Default)]
pub(super) struct Sinkhole {
    pub(super) submerged: bool,
    transition_time: f32,
    stalk_rpc: u8,
    remaining: f32,
    pub(super) cooldown: InconsistentAbilityCooldown,
    boost: f32,
    pub(super) obstacle: f32,
    slowdown: f32,
    last_position: [f32; 3],
    moving_until: Option<f64>,
    next_sync: f64,
    damage: Vec<(u32, i32, u8)>,
    /// Scp106Attack._nextAttack.
    pub(super) next_attack: f64,
    /// Scp106SinkholeController._lastActiveVigorAbility: 0 is Scp106StalkAbility,
    /// 1 is Scp106HuntersAtlasAbility (the order of AllSubroutines).
    last_ability: Option<u8>,
    pub(super) atlas: Option<AtlasRequest>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Sinkhole {
    /// Scp106SinkholeController.TargetTransitionDuration.
    pub(super) fn transition_time(&self) -> f32 {
        self.transition_time
    }
}

/// MagnitudeIgnoreY.
fn horizontal(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

impl Sinkhole {
    pub(super) fn animating(&self) -> bool {
        self.remaining > 0.
    }

    /// Scp106SinkholeController.SubmergeProgress > 0.
    fn submerge_progress_positive(&self) -> bool {
        self.submerged || self.animating()
    }

    /// Scp106Model.LateUpdate: _submergeAnim or _appearAnim at SubmergeProgress.
    pub(super) fn model_height(&self) -> f32 {
        let elapsed = if self.transition_time > 0. { 1. - self.remaining / self.transition_time } else { 1. };
        let keys: &[(f32, f32, f32)] = if self.submerged {
            &[(0., 0., -0.482767), (0.48085606, -0.60139745, -0.18273659), (1., -2.1, -1.4709921)]
        } else {
            &[(0.94, 0., 1.7307174), (1., -2.1, 3.2707188)]
        };
        let keys: Vec<_> = keys.iter().map(|&(t, v, slope)| (t, v, Some(slope), Some(slope))).collect();
        evaluate(&keys, if self.submerged { elapsed } else { 1. - elapsed })
    }

    /// Scp106SinkholeController.ServerSetSubmerged.
    fn transition(&mut self, now: f64, submerged: bool, time: f32) {
        self.submerged = submerged;
        self.remaining = time;
        self.transition_time = self.remaining;
        if !submerged {
            self.cooldown.trigger(now, 5.);
            self.boost = self.remaining + 5.;
        }
    }

    fn write(&self, w: &mut NetworkWriter) {
        w.write_bool(self.submerged);
        w.write_f32(self.transition_time);
        w.write_u8(self.last_ability.unwrap_or(u8::MAX));
        self.cooldown.write(w);
    }
    fn write_damage(&self, w: &mut NetworkWriter) {
        w.write_u8(self.damage.len() as u8);
        for &(_, player, amount) in &self.damage {
            PlayerId(player).write_to(w).unwrap();
            w.write_u8(amount);
        }
    }

    fn moving(&mut self, now: f64, position: [f32; 3]) -> bool {
        if distance(self.last_position, position) > 5. {
            self.last_position = position;
            self.moving_until = Some(now + 2.);
        }
        self.moving_until.is_some_and(|until| now <= until)
    }
}

impl World {
    /// Scp106SinkholeController.TargetSubmerged (ITeslaControllerRole.CanActivateShock).
    pub(crate) fn scp106_submerged(&self, id: u32) -> bool {
        self.movement.motors.get(&id).is_some_and(|m| m.sinkhole.submerged)
    }

    pub(super) fn disclose_106(
        &self,
        srv: &mut Server,
        id: u32,
        class: &str,
        audience: Recipients,
    ) {
        let sink = &self.movement.motors[&id].sinkhole;
        let position = srv.identity(id).unwrap().position;
        self.server_send_rpc(srv, id, class, audience, |w| match class {
            SINKHOLE => sink.write(w),
            "Scp106Attack" => w.write_f64(sink.next_attack),
            STALK => {
                w.write_u8(sink.stalk_rpc);
                if sink.stalk_rpc == 1 {
                    for v in position {
                        w.write_f32(v);
                    }
                }
            }
            VISIBILITY => sink.write_damage(w),
            ATLAS => {
                w.write_bool(sink.atlas.is_some());
                if sink.atlas.is_none() {
                    for v in position {
                        w.write_f32(v);
                    }
                }
            }
            _ => {}
        });
    }

    /// Scp106HuntersAtlasAbility.ServerProcessCmd: the room origin as a
    /// RelativePosition, then the target's x and z offsets in 1/50 m.
    pub(crate) fn hunters_atlas(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        let now = srv.local_time();
        if m.sinkhole.submerge_progress_positive() || !m.sinkhole.cooldown.is_ready(now) {
            return;
        }
        let Some(origin) = self.read_position(r) else {
            return;
        };
        let Some(room) = self.layout.room_at(origin) else {
            return;
        };
        let (Ok(x), Ok(z)) = (r.read_i16(), r.read_i16()) else {
            return;
        };
        let target = [
            origin[0] + f32::from(x) / atlas::SYNC_ACCURACY,
            origin[1],
            origin[2] + f32::from(z) / atlas::SYNC_ACCURACY,
        ];
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        if (position[1] - target[1]).abs() > atlas::HEIGHT_TOLERANCE {
            return;
        }
        let cost = horizontal(position, target) * atlas::COST_PER_METER;
        if cost > self.stats(id).map_or(0., |s| s.cur(StatId::Vigor)) {
            return;
        }
        let Some(asked) = ask!(self, srv, Scp106UsingAtlas { player: Player(id), position: target.into() }) else {
            return;
        };
        let target = crate::plugins::point(asked.position);
        // Plugins may choose another room.
        let room = self.layout.room_at(target).unwrap_or(room);
        let m = self.movement.motors.get_mut(&id).unwrap();
        m.sinkhole.atlas = Some(AtlasRequest { target, room, cost });
        self.disclose_106(srv, id, ATLAS, Recipients::Ready);
    }

    /// Scp106HuntersAtlasAbility.UpdateServerside once fully submerged.
    fn finish_atlas(&mut self, srv: &mut Server, id: u32) {
        let Some(request) = self.movement.motors[&id].sinkhole.atlas else {
            return;
        };
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let safe = self.atlas_safe_position(id, position, request);
        let distance = horizontal(safe, position);
        let now = srv.local_time();
        let stats = self.stats_mut(id);
        let vigor = stats.cur(StatId::Vigor)
            - (request.cost.min(distance * atlas::COST_PER_METER) + atlas::BASE_COST_PER_USE);
        stats.set(StatId::Vigor, vigor.clamp(0., 1.), now);
        self.override_position(srv, id, safe);
        self.movement.motors.get_mut(&id).unwrap().sinkhole.atlas = None;
        self.disclose_106(srv, id, ATLAS, Recipients::Ready);
        tell!(self, srv, Scp106UsedAtlas { player: Player(id), from: position.into() });
    }

    /// Scp106HuntersAtlasAbility.GetSafePosition over SafeLocationFinder.GetLocations.
    fn atlas_safe_position(&self, id: u32, position: [f32; 3], request: AtlasRequest) -> [f32; 3] {
        let mut result = position;
        let mut best = f32::MAX;
        let doors = (0..self.doors.len()).filter(|&i| self.atlas_destination_door(i, request.room));
        let doors = doors.map(|i| (self.door_position(i), self.doors.list[i].forward.into()));
        // ValidateDestinationConnection.
        for (door, _) in self.layout.safe_locations(|rooms| rooms.contains(&request.room), doors) {
            if (door[1] - request.target[1]).abs() > atlas::DOOR_HEIGHT_TOLERANCE {
                continue;
            }
            let candidate = self.atlas_closest_door_position(id, door, request.target);
            let d = horizontal(candidate, request.target).powi(2);
            if d <= best {
                best = d;
                result = candidate;
            }
        }
        result
    }

    /// Scp106HuntersAtlasAbility.ValidateDestinationDoor.
    fn atlas_destination_door(&self, i: usize, room: usize) -> bool {
        let d = &self.doors.list[i];
        if !matches!(d.kind, Kind::Breakable | Kind::Pryable | Kind::NonInteractable)
            || !self.doors.scp106_passable(i)
            || !d.rooms.contains(&room)
        {
            return false;
        }
        // DoorVariant.IsHunterAtlasPrevented: in this build only the three
        // Hcz079 armory doors list the Scp079Recontainer, which prevents the
        // teleport until the containment is unlocked.
        !(d.name() == Some("079_ARMORY") && !self.layout.recontainer.containment_unlocked)
    }

    /// Scp106HuntersAtlasAbility.ClosestDoorPosition.
    fn atlas_closest_door_position(&self, id: u32, door: [f32; 3], target: [f32; 3]) -> [f32; 3] {
        let (half, radius) = self.movement.motors[&id].body();
        let height = 2. * half;
        let mut dir = Vector::new(target[0] - door[0], 0., target[2] - door[2]);
        let mut distance = dir.norm();
        if distance > 0. {
            dir /= distance;
        }
        let origin = Vector::from(door) + Vector::y() * (atlas::HEIGHT_OFFSET + radius);
        loop {
            if let Some(pos) = self.atlas_sphere_cast(origin, dir, radius, height, distance) {
                return pos.into();
            }
            distance = atlas::MAX_RETAKE_RANGE.min(distance - radius);
            if distance < radius {
                break;
            }
        }
        [door[0], door[1] + height, door[2]]
    }

    /// Scp106HuntersAtlasAbility.TrySphereCast against FpcStateProcessor.Mask
    /// without Scp106MovementModule.PassableDetectionMask.
    fn atlas_sphere_cast(
        &self,
        origin: Vector<f32>,
        dir: Vector<f32>,
        radius: f32,
        height: f32,
        distance: f32,
    ) -> Option<Vector<f32>> {
        // Native query word: player-solid shapes outside the passable layers.
        const MASK: u32 = 1 << 18;
        let scene = &self.layout.scene;
        // Unity reports the contact point; offsetting it by 1.1 radii along
        // the normal leaves the sphere centre 0.1 radii off the surface.
        let point = match scene.sphere_cast(origin.into(), radius, dir * (distance + radius), MASK) {
            Some(hit) => {
                origin + dir * hit.distance
                    + hit.normal * radius * (atlas::NORMAL_MULTIPLIER - 1.)
            }
            None => origin + dir * distance,
        };
        let probe = point + Vector::y() * atlas::HEIGHT_OFFSET;
        let floor = scene
            .sphere_cast(probe.into(), 0., -Vector::y() * atlas::GROUND_DETECTOR_HEIGHT, MASK)
            .filter(|h| h.distance > 0.)?;
        let ground = probe - Vector::y() * floor.distance;
        // Any collider next to a TeslaGate component: its frame.
        if self.teslas.gates.iter().any(|g| scene.touches_object(ground.into(), radius * 2., g.position)) {
            return None;
        }
        let bottom = ground + Vector::y() * (atlas::HEIGHT_OFFSET + radius);
        let top = bottom + Vector::y() * (height - radius - atlas::HEIGHT_OFFSET);
        for t in [0., 0.5, 1.] {
            if scene.overlap(bottom.lerp(&top, t).into(), radius, MASK) {
                return None;
            }
        }
        if !scene.passable_path(bottom.into(), dir * distance) {
            return None;
        }
        Some(ground + Vector::y() * height)
    }

    pub(crate) fn toggle_stalk(&mut self, srv: &mut Server, id: u32) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        if !m.grounded || m.sinkhole.animating() || !m.sinkhole.cooldown.is_ready(srv.local_time())
        {
            return;
        }
        if !m.effects.stalking && self.stats(id).unwrap().cur(StatId::Vigor) < 0.35 {
            self.movement
                .motors
                .get_mut(&id)
                .unwrap()
                .sinkhole
                .stalk_rpc = 2;
            self.server_send_rpc(srv, id, STALK, Recipients::Owner, |w| w.write_u8(2));
            return;
        }
        self.set_stalk(srv, id, !m.effects.stalking);
    }

    fn set_stalk(&mut self, srv: &mut Server, id: u32, active: bool) {
        let player = Player(id);
        if !allowed!(self, srv, Scp106ChangingStalk { player, active }) {
            return;
        }
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        m.effects.stalking = active;
        m.sinkhole.stalk_rpc = u8::from(!active);
        self.send_stalk(srv, id, Recipients::Ready);
        tell!(self, srv, Scp106ChangedStalk { player, active });
    }

    pub(crate) fn send_stalk(&self, srv: &mut Server, id: u32, audience: Recipients) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        self.server_send_rpc(srv, id, STALK, audience, |w| {
            w.write_u8(u8::from(!m.effects.stalking));
            if !m.effects.stalking {
                for v in position {
                    w.write_f32(v);
                }
            }
        });
    }

    pub(super) fn tick_106(&mut self, srv: &mut Server, id: u32, dt: f32) {
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let now = srv.local_time();
        let active = m.effects.stalking;
        let sink = &mut m.sinkhole;
        // Scp106SinkholeController.Update: the first vigor ability that wants
        // to be submerged wins; otherwise emerge with the last one's EmergeTime.
        if !sink.submerge_progress_positive() {
            sink.last_ability = None;
        }
        let wanted = if active {
            Some((0, atlas::STALK_SUBMERGE_TIME))
        } else {
            sink.atlas.map(|_| (1, atlas::SUBMERGE_TIME))
        };
        if let Some((ability, _)) = wanted {
            sink.last_ability = Some(ability);
        }
        let changed = wanted.is_some() != sink.submerged;
        if changed {
            let time = wanted.map_or(atlas::EMERGE_TIME, |w| w.1);
            sink.transition(now, wanted.is_some(), time);
        } else {
            sink.remaining = (sink.remaining - dt).max(0.);
        }
        m.effects.sinkhole_hidden = sink.submerged && !sink.animating();
        let target = if sink.submerged { 1. } else { sink.obstacle };
        sink.slowdown += (target - sink.slowdown).clamp(-5.5 * dt, 5.5 * dt);
        let mut speed = if sink.animating() {
            m.speeds[2] * (1. - 1.5 * dt).max(0.)
        } else if sink.submerged {
            7. // Scp106MovementModule._stalkSpeed
        } else {
            let speeds = crate::layout::settings(Role::Scp106).unwrap().speeds;
            speeds[2] + (speeds[1] - speeds[2]) * sink.slowdown
        };
        if sink.boost > 0. {
            speed *= 1.175;
            sink.boost -= dt;
        }
        m.speeds[1..4].fill(speed);
        if changed {
            let sink = &self.movement.motors[&id].sinkhole;
            if !sink.submerged {
                let duration = sink.transition_time;
                self.achievements_emerged(id, now, duration);
            }
            self.server_send_rpc(srv, id, SINKHOLE, Recipients::Ready, |w| {
                self.movement.motors[&id].sinkhole.write(w);
            });
            return;
        }
        if sink.animating() {
            return;
        }
        if sink.atlas.is_some() && sink.submerged {
            self.finish_atlas(srv, id);
            return;
        }
        let m = self.movement.motors.get_mut(&id).unwrap();
        let sink = &mut m.sinkhole;
        let rate = if active {
            if m.velocity == [0.; 3] {
                -0.06
            } else {
                -0.09
            }
        } else if sink.moving(now, position) {
            0.03
        } else {
            return;
        };
        let grounded = m.grounded;
        let stats = self.stats_mut(id);
        let vigor = (stats.cur(StatId::Vigor) + dt * rate).clamp(0., 1.);
        stats.set(StatId::Vigor, vigor, now);
        if active && grounded && vigor == 0. {
            self.set_stalk(srv, id, false);
        }
    }

    /// RefreshDamageDictionary includes five extra meters of tolerance on the server.
    pub(super) fn sync_stalk_visibility(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        let Some(origin) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let mut damage = std::mem::take(&mut m.sinkhole.damage);
        damage.clear();
        for &other in ids {
            let Some(role) = self.current_role(other) else {
                continue;
            };
            if !is_enemy(Role::Scp106.team(), role.role.team())
                || !self.movement.motors.contains_key(&other)
            {
                continue;
            }
            let Some(pos) = srv.identity(other).map(|i| i.position) else {
                continue;
            };
            let Some(effects) = self.get::<PlayerEffectsController>(other, 2) else {
                continue;
            };
            let amount = if effects.values[MovementEffect::Traumatized as usize] != 0 {
                0
            } else {
                let Some(stats) = self.stats(other) else {
                    continue;
                };
                let missing = (stats.max(StatId::Health) - stats.cur(StatId::Health)).floor();
                if missing == 0. || distance(origin, pos) - 5. > missing * 0.3 + 4. {
                    continue;
                }
                missing as u8
            };
            if let Some(player) = self.player_id(other) {
                damage.push((other, player, amount));
            }
        }
        let sink = &mut self.movement.motors.get_mut(&id).unwrap().sinkhole;
        sink.damage = damage;
        if srv.local_time() < sink.next_sync {
            return;
        }
        sink.next_sync = srv.local_time() + f64::from(0.08f32);
        self.server_send_rpc(srv, id, VISIBILITY, Recipients::Owner, |w| {
            self.movement.motors[&id].sinkhole.write_damage(w);
        });
    }

    /// Scp106VisibilityController.CheckPlayer, after the sinkhole is fully hidden.
    pub(super) fn visible_from_sinkhole(
        &self,
        viewer: u32,
        target: &Motor,
        origin: [f32; 3],
    ) -> bool {
        let Some(&(_, _, amount)) = target.sinkhole.damage.iter().find(|v| v.0 == viewer) else {
            return false;
        };
        let Some(motor) = self.movement.motors.get(&viewer) else {
            return false;
        };
        if !target.effects.stalking {
            return true;
        }
        let Some(effects) = self.get::<PlayerEffectsController>(viewer, 2) else {
            return false;
        };
        if effects.values[MovementEffect::Invigorated as usize] != 0 {
            return false;
        }
        if effects.values[MovementEffect::Traumatized as usize] != 0 {
            return true;
        }
        let p = motor.reported;
        self.layout
            .absolute(p.waypoint, p.relative)
            .is_some_and(|pos| distance(origin, pos) < f32::from(amount) * 0.3 + 4.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        damage::{DamageHandler, Firearm, Kind},
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    fn command(l: &mut Lobby, id: u32) {
        l.world.process_subroutine(
            &mut l.server,
            id,
            Received {
                index: 3,
                role: Role::Scp106 as i8,
                target: 0,
                payload: vec![],
            },
        );
    }

    #[tokio::test]
    async fn stalk_and_sinkhole_are_distinct_transitions() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (id, human) = (l.players[0], l.players[1]);
        l.set_role(id, Role::Scp106);
        l.set_role(human, Role::ClassD);
        l.drain();
        let player = l.world.player_id(id).unwrap() as u8;
        let header = sl_mirror::message_id(MESSAGE).to_le_bytes();
        command(&mut l, id);
        assert_eq!(
            l.outgoing(id, MESSAGE),
            [vec![header[0], header[1], 3, player, 3, 1, 2]]
        );
        assert!(l.outgoing(human, MESSAGE).is_empty());
        l.world.stats_mut(id).set(StatId::Vigor, 0.35, 0.);
        command(&mut l, id);
        l.world.tick_106(&mut l.server, id, 0.02);
        let mut sink = vec![header[0], header[1], 1, player, 3, 22, 1];
        sink.extend(3.1f32.to_le_bytes());
        sink.extend([0; 17]); // ability ordinal, next use, initial time
        assert_eq!(
            l.outgoing(human, MESSAGE),
            [vec![header[0], header[1], 3, player, 3, 1, 0], sink]
        );
        command(&mut l, id); // locked during submersion
        assert!(l.world.motor_stalking(id));
        assert!(!l.world.sinkhole_hidden(id));
        let shot = DamageHandler::new(
            Kind::Firearm(Firearm::default()),
            20.,
            l.world.footprint(human),
        );
        assert!(l.world.deal_damage(&mut l.server, id, shot.clone()));
        assert_eq!(l.world.hume_provider(&l.server, id).1, 0.);
        l.world.tick_106(&mut l.server, id, 3.);
        assert_eq!(l.world.stats(id).unwrap().cur(StatId::Vigor), 0.35);
        l.world.tick_106(&mut l.server, id, 0.11);
        assert!(l.world.sinkhole_hidden(id));
        assert!(!l.world.deal_damage(&mut l.server, id, shot.clone()));
        assert_eq!(l.world.hume_provider(&l.server, id).1, 35.);
        assert!((l.world.stats(id).unwrap().cur(StatId::Vigor) - 0.3434).abs() < 1e-5);
        command(&mut l, id);
        l.world.tick_106(&mut l.server, id, 0.02);
        assert!(!l.world.sinkhole_hidden(id));
        assert!(l.world.deal_damage(&mut l.server, id, shot));
        let mut emerged = vec![header[0], header[1], 3, player, 3, 13, 1];
        for v in l.server.identity(id).unwrap().position {
            emerged.extend(v.to_le_bytes());
        }
        let mut cooldown = vec![header[0], header[1], 1, player, 3, 22, 0];
        cooldown.extend(1f32.to_le_bytes());
        cooldown.push(0);
        cooldown.extend(5f64.to_le_bytes());
        cooldown.extend(0f64.to_le_bytes());
        assert_eq!(l.outgoing(human, MESSAGE), [emerged, cooldown]);
        l.world.tick_106(&mut l.server, id, 1.1);
        l.world.stats_mut(id).set(StatId::Vigor, 1., 0.);
        command(&mut l, id);
        assert!(!l.world.motor_stalking(id));
    }

    #[tokio::test]
    async fn hunters_atlas_stops_at_restricted_doors_and_tesla_gates() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.spawn_host(&mut l.server);
        let teslas = &l.world.teslas.gates;
        assert!(!teslas.is_empty());
        for gate in teslas {
            let [x, y, z] = gate.position;
            let near = |y| l.world.layout.scene.touches_object([x, y, z], 0.8, gate.position);
            assert!(near(y) && !near(y + 9.), "{:?}", gate.position);
        }
        let door = (0..l.world.doors.len())
            .find(|&i| l.world.doors.list[i].kind == crate::layout::doors::Kind::Breakable)
            .unwrap();
        l.world.door_set_target(door, false);
        l.world.update_doors(5.);
        l.world.update_doors(5.);
        let (net, component) = l.world.doors.list[door].views[0];
        let leaf = l.world.layout.scene.leaves(net, component)[0].2;
        let at = Vector::from(l.world.door_position(door)) + Vector::y() * 1.2;
        let crossing = |l: &Lobby| {
            [Vector::x(), Vector::z()]
                .iter()
                .all(|&d| l.world.layout.scene.passable_path((at - d * 2.).into(), d * 4.))
        };
        assert!(crossing(&l), "{leaf:?}");
        l.world.door_set_scp106_passable(door, false);
        l.world.door_change_lock(door, 8, true);
        l.world.update_doors(0.02);
        assert!(!l.world.doors.scp106_passable(door));
        assert!(!crossing(&l));
    }

    #[tokio::test]
    async fn hunters_atlas_submerges_then_emerges_beside_a_door_of_the_room() {
        let mut l = Lobby::new(1, Default::default()).await;
        let id = l.players[0];
        l.world.spawn_host(&mut l.server);
        l.set_role(id, Role::Scp106);
        let (door, room) = (0..l.world.doors.len())
            .find_map(|i| {
                let room = *l.world.doors.list[i].rooms.first()?;
                l.world.atlas_destination_door(i, room).then_some((i, room))
            })
            .unwrap();
        let origin = l.world.layout.room_info(room).1;
        let mut start = l.world.door_position(door);
        start[1] += 1.;
        start[0] += 10.;
        l.server.identity_mut(id).unwrap().position = start;
        l.world.stats_mut(id).set(StatId::Vigor, 1., 0.);
        let mut w = sl_mirror::NetworkWriter::new();
        l.world.layout.relative(origin, 0.).unwrap().write_position(&mut w);
        w.write_i16(0);
        w.write_i16(0);
        l.drain();
        l.world.hunters_atlas(&mut l.server, id, &mut NetworkReader::new(w.as_slice()));
        assert_eq!(l.world.movement.motors[&id].sinkhole.atlas.map(|a| a.room), Some(room));
        l.world.tick_106(&mut l.server, id, 0.02);
        assert!(l.world.movement.motors[&id].ability_locked());
        assert_eq!(l.world.movement.motors[&id].sinkhole.last_ability, Some(1));
        l.world.tick_106(&mut l.server, id, 2.1);
        l.world.tick_106(&mut l.server, id, 0.02);
        let m = &l.world.movement.motors[&id].sinkhole;
        assert!(m.atlas.is_none() && !m.submerged && m.animating());
        let end = l.server.identity(id).unwrap().position;
        assert_ne!(end, start);
        let vigor = l.world.stats(id).unwrap().cur(StatId::Vigor);
        assert!(vigor <= 0.85 && vigor > 0.);
        // The sinkhole cooldown rejects a second use.
        l.world.hunters_atlas(&mut l.server, id, &mut NetworkReader::new(w.as_slice()));
        assert!(l.world.movement.motors[&id].sinkhole.atlas.is_none());
    }

    #[tokio::test]
    async fn private_wound_list_and_observer_visibility() {
        let mut l = Lobby::new(3, Default::default()).await;
        let (id, wounded, healthy) = (l.players[0], l.players[1], l.players[2]);
        l.set_role(id, Role::Scp106);
        l.set_role(wounded, Role::ClassD);
        l.set_role(healthy, Role::ClassD);
        l.world.stats_mut(wounded).set(StatId::Health, 80.4, 0.);
        l.world.stats_mut(id).set(StatId::Vigor, 1., 0.);
        command(&mut l, id);
        l.world.tick_106(&mut l.server, id, 0.01);
        l.world.tick_106(&mut l.server, id, 3.1);
        l.world
            .movement
            .motors
            .get_mut(&id)
            .unwrap()
            .modifiers
            .sinkhole_hidden = true;
        l.drain();
        l.world.sync_stalk_visibility(&mut l.server, id, &l.players);
        let packet = l.outgoing(id, MESSAGE);
        assert_eq!(packet.len(), 1);
        assert_eq!(
            &packet[0][2..],
            &[
                4,
                l.world.player_id(id).unwrap() as u8,
                3,
                3,
                1,
                l.world.player_id(wounded).unwrap() as u8,
                19
            ]
        );
        assert!(l.outgoing(wounded, MESSAGE).is_empty());
        assert!(l.world.validate_visibility(&l.server, wounded, id).0);
        assert!(!l.world.validate_visibility(&l.server, healthy, id).0);
        l.world
            .set_movement_effect(wounded, MovementEffect::Invigorated, 1);
        assert!(!l.world.validate_visibility(&l.server, wounded, id).0);
        l.world
            .set_movement_effect(healthy, MovementEffect::Traumatized, 1);
        l.world.sync_stalk_visibility(&mut l.server, id, &l.players);
        assert!(l.world.validate_visibility(&l.server, healthy, id).0);
        assert!(l.outgoing(id, MESSAGE).is_empty());
    }
}
