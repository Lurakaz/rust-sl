//! What a dummy's own client would do: its role reads the keys pressed through
//! the dummy actions and sends the same commands a player sends.
use super::{motor, scp106_attack, scp173, scp939, Melee, SpawnPoint, World};
use crate::{
    dummies::keys::{Edge, Key, Listener},
    layout::geometry::ATTACK,
    roles::is_enemy,
    subroutines::Received,
};
use rapier3d::{na::UnitQuaternion, prelude::Vector};
use sl_core::Server;
use sl_mirror::NetworkWriter;

/// Scp049AttackAbility and Scp173SnapAbility ray lengths.
const DOCTOR_REACH: f32 = 1.728;
const SNAP_REACH: f32 = 1.5;
/// Scp049SenseAbility._dotThreshold and _distanceThreshold.
const SENSE_DOT: f32 = 0.88;
const SENSE_DISTANCE: f32 = 350.;
/// Scp3114Strangle._targetAcquisitionMaxDistance and _maxKeyHoldTime.
const STRANGLE_DISTANCE: f32 = 1.8;
const STRANGLE_HOLD: f32 = 1.;
/// KeyHoldThreshold of Scp096RageCycleAbility and Scp953QuickDisguiseAbility.
const HOLD: f32 = 0.4;
/// Scp096AttackAbility.HumanHitRange squared and its client cooldown.
const SLAP_RANGE_SQR: f32 = 9.;
const SLAP_COOLDOWN: f64 = 0.6f32 as f64;
/// MimicPointPlace cooldown.
const PLACE_COOLDOWN: f64 = 0.2f32 as f64;
/// Scp939AmnesticCloudAbility.WhitelistedFloors by RoomName.
const CLOUD_FLOORS: [(u8, &[f32]); 5] = [
    (34, &[-0.527]),
    (32, &[3.767]),
    (20, &[1.19]),
    (18, &[-4.334]),
    (16, &[-75.33, -72.33, -70.26]),
];
const FLOOR_TOLERANCE: f32 = 0.2;

/// The constants of a ScpAttackAbilityBase.
pub(super) struct Attack {
    pub delay: f64,
    pub cooldown: f64,
    /// SelfRepeating.
    pub repeating: bool,
    /// DetectionOffset + DetectionRadius.
    pub reach: f32,
}
const fn attack(delay: f32, cooldown: f32, repeating: bool, reach: f32) -> Attack {
    Attack { delay: delay as f64, cooldown: cooldown as f64, repeating, reach }
}
pub(super) const ZOMBIE: Attack = attack(0., 1.3, false, 1.2);
const PECK: Attack = attack(0., 0.6, false, 1.2);
const SLAP: Attack = attack(0.3, 0.5, true, 1.8);
const CLAW: Attack = attack(0.15, 0.72, true, 1.67);
pub(super) const SLASH: Attack = attack(0.29, 0.6, true, 1.8);

pub(super) fn write_quaternion(w: &mut NetworkWriter, q: UnitQuaternion<f32>) {
    for v in [q.i, q.j, q.k, q.w] {
        w.write_f32(v);
    }
}
/// LowPrecisionQuaternion.
fn write_low_quaternion(w: &mut NetworkWriter, q: UnitQuaternion<f32>) {
    for v in [q.i, q.j, q.k, q.w] {
        w.write_i8((v * 127.) as i8);
    }
}

impl World {
    /// SubroutineBase.ClientSendCmd of a dummy, whose connection is local.
    pub(crate) fn dummy_send(&mut self, srv: &mut Server, id: u32, class: &str, write: impl FnOnce(&World, &mut NetworkWriter)) {
        let Some(role) = self.current_role(id).map(|r| r.role) else {
            return;
        };
        let Some(index) = self.subroutine_index(role, class) else {
            return;
        };
        let mut w = NetworkWriter::new();
        write(self, &mut w);
        let payload = w.as_slice().to_vec();
        self.process_subroutine(srv, id, Received { index, target: 0, role: role as i8, payload });
    }

    /// Enemies with an FPC within a squared distance of the dummy, by hub.
    pub(crate) fn dummy_enemies(&self, srv: &Server, id: u32, range_sqr: f32) -> Vec<(u32, Vector<f32>)> {
        let (Some(role), Some(at)) = (self.current_role(id), srv.identity(id)) else {
            return Vec::new();
        };
        let at = Vector::from(at.position);
        let hubs = self.hub_ids().into_iter().filter(|&hub| {
            let enemy = self.current_role(hub).is_some_and(|r| is_enemy(role.role.team(), r.role.team()));
            hub != id && enemy && self.movement.active(hub)
        });
        hubs.filter_map(|hub| Some((hub, Vector::from(srv.identity(hub)?.position))))
            .filter(|(_, p)| (p - at).norm_squared() <= range_sqr)
            .collect()
    }

    /// The enemy whose hitbox the camera ray reaches first.
    fn dummy_aim(&self, srv: &Server, id: u32, range: f32) -> Option<(u32, Vector<f32>)> {
        let (camera, rotation) = self.camera_pose(srv, id)?;
        let forward = rotation * Vector::z();
        let mut nearest = range;
        let mut hit = None;
        for &other in self.movement.motors.keys().filter(|&&other| other != id) {
            let Some(at) = srv.identity(other).map(|i| Vector::from(i.position)) else {
                continue;
            };
            if let Some((d, _)) = self.hitboxes(other, at).and_then(|b| b.raycast(camera, forward, nearest)) {
                (nearest, hit) = (d, Some((other, at)));
            }
        }
        let end = camera + forward * nearest;
        let clear = !self.layout.scene.obstructed(camera.into(), end.into(), ATTACK);
        let team = self.current_role(id)?.role.team();
        hit.filter(|(o, _)| clear && self.current_role(*o).is_some_and(|r| is_enemy(team, r.role.team())))
    }

    /// RagdollAbilityBase.CanFindCorpse: the body the camera points at.
    fn dummy_body(&self, srv: &Server, id: u32, range: f32) -> Option<u32> {
        let (camera, rotation) = self.camera_pose(srv, id)?;
        let forward = rotation * Vector::z();
        let hits = self.deaths.ragdolls.keys().filter_map(|&net| {
            let distance = self.deaths.rigs.raycast(net, camera, forward, range)?;
            Some((distance, net))
        });
        let (distance, net) = hits.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        let end = camera + forward * distance;
        let clear = !self.layout.scene.obstructed(camera.into(), end.into(), ATTACK);
        (clear && self.corpse_near(srv, id, net, range)).then_some(net)
    }
    fn dummy_corpse(&mut self, srv: &mut Server, id: u32, class: &str, range: f32, edge: Edge, ready: bool) {
        let body = match edge {
            Edge::Down if ready => match self.dummy_body(srv, id, range) {
                Some(net) => net,
                None => return,
            },
            // ClientTryCancel sends a null ragdoll.
            Edge::Up => 0,
            _ => return,
        };
        self.dummy_send(srv, id, class, |_, w| {
            w.write_u32(body);
            if body != 0 {
                w.write_u8(0);
            }
        });
    }

    /// ScpAttackAbilityBase.OnClientUpdate and OnKeyDown.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dummy_attack(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener, dt: f32, attack: &Attack, allowed: bool) {
        let edge = a.update(Key::Shoot, true, dt);
        let now = srv.local_time();
        let wanted = if attack.repeating { a.held } else { edge == Edge::Down };
        if a.started.is_none() && wanted && allowed && now >= a.ready_at {
            a.ready_at = now + attack.cooldown;
            a.started = Some(now);
            // AttackTriggered: an empty RelativePosition.
            self.dummy_send(srv, id, class, |_, w| w.write_u8(0));
        }
        if a.started.is_none_or(|start| now - start < attack.delay) {
            return;
        }
        a.started = None;
        let (Some((_, rotation)), Some(at)) = (self.camera_pose(srv, id), srv.identity(id).map(|i| i.position)) else {
            return;
        };
        let targets = self.dummy_enemies(srv, id, attack.reach * attack.reach);
        self.dummy_send(srv, id, class, |world, w| {
            world.write_relative_position(w, at);
            write_low_quaternion(w, rotation);
            for (hub, position) in targets {
                scp939::write_hub(world, w, Some(hub));
                world.write_relative_position(w, position.into());
            }
        });
    }

    /// Scp049SenseAbility.CanFindTarget.
    fn dummy_sense(&self, srv: &Server, id: u32) -> Option<u32> {
        let (camera, rotation) = self.camera_pose(srv, id)?;
        let at = Vector::from(srv.identity(id)?.position);
        let (mut distance, mut threshold, mut best) = (SENSE_DISTANCE * SENSE_DISTANCE, SENSE_DOT, None);
        for (hub, position) in self.dummy_enemies(srv, id, f32::MAX) {
            let mut direction = position - camera;
            let mut forward = rotation * Vector::z();
            if (position.y - at.y).abs() < 0.1 && direction.norm_squared() < 4.5 {
                forward.y = 0.;
                forward = forward.try_normalize(1e-5).unwrap_or_default();
                direction.y = 0.;
            }
            let dot = forward.dot(&direction.try_normalize(1e-5).unwrap_or_default());
            let sqr = (position - at).norm_squared();
            if dot < threshold || sqr > distance {
                continue;
            }
            let radius = self.movement.motors[&hub].body().1;
            let mask = crate::layout::geometry::VISION;
            if self.camera(srv, hub).is_some_and(|c| self.sees(srv, id, c, radius, SENSE_DISTANCE, mask)) {
                (distance, threshold, best) = (sqr, dot, Some(hub));
            }
        }
        best
    }

    /// Scp3114Strangle.ClientAttack.
    fn dummy_strangle(&self, srv: &Server, id: u32) -> Option<u32> {
        let (camera, rotation) = self.camera_pose(srv, id)?;
        let melee = Melee::from_pose(camera, rotation);
        let range = STRANGLE_DISTANCE * STRANGLE_DISTANCE;
        let targets = self.dummy_enemies(srv, id, range).into_iter();
        let (score, target) = targets
            .filter(|(hub, _)| !self.blocked_grip(srv, id, *hub))
            .filter_map(|(hub, _)| Some((melee.order(self, srv, hub)?, hub)))
            .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))?;
        // _targetAcquisitionMinDot is 1: the camera ray crosses the capsule.
        (score.0 >= 1. - 1e-5).then_some(target)
    }

    /// Scp173TeleportAbility.BestTarget.
    fn dummy_blink_target(&self, srv: &Server, id: u32, destination: Vector<f32>) -> Option<u32> {
        let (mut best, mut result) = (f32::MAX, None);
        for (hub, mut position) in self.dummy_enemies(srv, id, f32::MAX) {
            let mut from = destination;
            if (position.y - from.y).abs() < scp173::KILL_HEIGHT {
                position.y = 0.;
                from.y = 0.;
            }
            let sqr = (position - from).norm_squared();
            if sqr > best {
                continue;
            }
            if self.layout.scene.obstructed(from.into(), position.into(), ATTACK) {
                best = sqr.min(scp173::KILL_RADIUS_SQR);
            } else {
                (best, result) = (sqr, Some(hub));
            }
        }
        result.filter(|_| best <= scp173::KILL_RADIUS_SQR)
    }

    /// Scp939AmnesticCloudAbility.ValidateFloor.
    fn cloud_floor(&self, srv: &Server, id: u32) -> bool {
        let (Some(at), Some(m)) = (srv.identity(id).map(|i| i.position), self.movement.motors.get(&id)) else {
            return false;
        };
        let Some(room) = self.layout.room_at(at) else {
            return false;
        };
        let name = self.layout.room_name(room);
        let height = self.layout.room_info(room).1[1] - at[1];
        let floors = CLOUD_FLOORS.iter().filter(|f| f.0 == name).flat_map(|f| f.1);
        if floors.into_iter().any(|floor| (height + floor).abs() <= FLOOR_TOLERANCE) {
            return true;
        }
        let half = m.body().0;
        (0..self.doors.len()).any(|i| {
            self.doors.list[i].rooms.contains(&room)
                && (self.door_position(i)[1] - at[1] + half).abs() < FLOOR_TOLERANCE
        })
    }

    /// Update of one subroutine of a dummy.
    pub(crate) fn update_dummy_ability(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener, dt: f32) {
        let now = srv.local_time();
        if class.starts_with("Scp079") {
            return self.update_dummy_computer(srv, id, class, a);
        }
        if class.starts_with("Scp953") || class == "VoiceLineManagerSubroutine" {
            return self.update_dummy_fox(srv, id, class, a, dt);
        }
        let at = srv.identity(id).map_or([0.; 3], |i| i.position);
        let Some((_, rotation)) = self.camera_pose(srv, id) else {
            return;
        };
        match class {
            "ZombieAttackAbility" => self.dummy_attack(srv, id, class, a, dt, &ZOMBIE, true),
            "Scp1507AttackAbility" => self.dummy_attack(srv, id, class, a, dt, &PECK, true),
            "Scp3114Slap" => {
                let allowed = self.skeleton_free(id);
                self.dummy_attack(srv, id, class, a, dt, &SLAP, allowed);
            }
            "Scp939ClawAbility" => {
                let allowed = self.movement.dogs.get(&id).is_some_and(|d| d.state == 0. && !d.cloud_target);
                self.dummy_attack(srv, id, class, a, dt, &CLAW, allowed);
            }

            "Scp049AttackAbility" => {
                if a.update(Key::Shoot, true, dt) == Edge::Down {
                    if let Some((target, _)) = self.dummy_aim(srv, id, DOCTOR_REACH) {
                        self.dummy_send(srv, id, class, |world, w| scp939::write_hub(world, w, Some(target)));
                    }
                }
            }
            "Scp049CallAbility" => self.dummy_press(srv, id, class, a, Key::Reload, dt),
            "Scp049SenseAbility" => {
                if a.update(Key::ToggleFlashlight, true, dt) == Edge::Down {
                    let target = self.dummy_sense(srv, id);
                    self.dummy_send(srv, id, class, |world, w| scp939::write_hub(world, w, target));
                }
            }
            "Scp049ResurrectAbility" => {
                let edge = a.update(Key::Interact, true, dt);
                self.dummy_corpse(srv, id, class, 3.5, edge, true);
            }
            "ZombieConsumeAbility" => {
                let edge = a.update(Key::Interact, true, dt);
                let ready = self.movement.motors[&id].bloodlust.attack.base.is_ready(now);
                self.dummy_corpse(srv, id, class, 3.3, edge, ready);
            }

            "Scp096AttackAbility" => {
                let edge = a.update(Key::Shoot, true, dt);
                if edge == Edge::Down && now >= a.ready_at && self.can_slap(id) {
                    a.ready_at = now + SLAP_COOLDOWN;
                    let targets = self.dummy_enemies(srv, id, SLAP_RANGE_SQR);
                    self.dummy_send(srv, id, class, |world, w| {
                        world.write_relative_position(w, at);
                        write_quaternion(w, rotation);
                        for (hub, position) in targets {
                            scp939::write_hub(world, w, Some(hub));
                            world.write_relative_position(w, position.into());
                        }
                    });
                }
            }
            "Scp096ChargeAbility" => self.dummy_press(srv, id, class, a, Key::Zoom, dt),
            "Scp096RageCycleAbility" => {
                a.update(Key::Reload, true, dt);
                if a.time >= HOLD {
                    a.force_release();
                    self.dummy_send(srv, id, class, |_, _| {});
                }
            }
            "Scp096TryNotToCryAbility" => {
                if a.update(Key::Zoom, true, dt) == Edge::Down {
                    let Some(point) = self.layout.relative(at, 0.) else {
                        return;
                    };
                    let local = self.layout.anchor_rotation(point.waypoint).inverse() * rotation;
                    self.dummy_send(srv, id, class, |_, w| {
                        point.write_position(w);
                        write_quaternion(w, local);
                    });
                }
            }

            "Scp106Attack" => {
                if a.update(Key::Shoot, true, dt) == Edge::Down {
                    let own = Vector::from(at);
                    let forward = rotation * Vector::z();
                    let mut best: Option<(f32, u32, Vector<f32>)> = None;
                    for (hub, position) in self.dummy_enemies(srv, id, scp106_attack::MAX_RANGE_SQR) {
                        let dot = (position - own).try_normalize(1e-5).unwrap_or_default().dot(&forward);
                        if dot >= best.map_or(-1., |b| b.0) {
                            best = Some((dot, hub, position));
                        }
                    }
                    if let Some((_, hub, position)) = best {
                        self.dummy_send(srv, id, class, |world, w| {
                            scp939::write_hub(world, w, Some(hub));
                            world.write_relative_position(w, position.into());
                            write_quaternion(w, rotation);
                            world.write_relative_position(w, at);
                        });
                    }
                }
            }
            "Scp106StalkAbility" => self.dummy_press(srv, id, class, a, Key::Run, dt),
            // The menu it opens has no server side for a dummy.
            "Scp106HuntersAtlasAbility" => {
                a.update(Key::Inventory, true, dt);
            }

            "Scp1507VocalizeAbility" => {
                if a.update(Key::ToggleFlashlight, true, dt) == Edge::Up {
                    self.dummy_send(srv, id, class, |_, _| {});
                }
            }

            "Scp173BreakneckSpeedsAbility" => self.dummy_press(srv, id, class, a, Key::Run, dt),
            "Scp173TantrumAbility" => self.dummy_press(srv, id, class, a, Key::ToggleFlashlight, dt),
            "Scp173SnapAbility" => {
                if a.update(Key::Shoot, true, dt) == Edge::Down && !self.speeding(id) {
                    if let Some((target, position)) = self.dummy_aim(srv, id, SNAP_REACH) {
                        self.dummy_send(srv, id, class, |world, w| {
                            scp939::write_hub(world, w, Some(target));
                            world.write_relative_position(w, position.into());
                            world.write_relative_position(w, at);
                            write_low_quaternion(w, rotation);
                        });
                    }
                }
            }
            "Scp173TeleportAbility" => self.update_dummy_blink(srv, id, class, a, dt, rotation),

            "Scp3114Disguise" => {
                let edge = a.update(Key::Interact, true, dt);
                self.dummy_corpse(srv, id, class, 3.5, edge, true);
            }
            // Its hold timer only runs for the local player.
            "Scp3114Reveal" => {
                a.update(Key::Reload, true, dt);
            }
            "Scp3114Strangle" => self.update_dummy_strangle(srv, id, class, a, dt),

            "Scp939AmnesticCloudAbility" => match a.update(Key::ToggleFlashlight, true, dt) {
                Edge::Down => {
                    a.flag = self.movement.dogs[&id].cloud_cd.is_ready(now) && self.cloud_floor(srv, id);
                    let target = a.flag;
                    self.dummy_send(srv, id, class, |_, w| w.write_bool(target));
                }
                Edge::Up if std::mem::take(&mut a.flag) => {
                    self.dummy_send(srv, id, class, |_, w| w.write_bool(false));
                }
                _ => {}
            },
            "Scp939FocusKeySync" => {
                if a.update(Key::Sneak, true, dt) != Edge::None {
                    let held = a.held;
                    self.dummy_send(srv, id, class, |_, w| w.write_bool(held));
                }
            }
            "Scp939LungeAbility" => {
                // Scp939Motor turns the requested lunge into a jump.
                if a.update(Key::Shoot, true, dt) == Edge::Down && self.lunge_ready(id) {
                    self.movement.motors.get_mut(&id).unwrap().jump = true;
                }
                if self.lunging(id) {
                    if let Some((target, position)) = self.dummy_leap_target(srv, id, dt) {
                        self.dummy_send(srv, id, class, |world, w| {
                            world.write_relative_position(w, at);
                            scp939::write_hub(world, w, Some(target));
                            world.write_relative_position(w, position.into());
                        });
                    }
                }
            }
            "MimicPointPlace" if a.update(Key::Zoom, true, dt) == Edge::Down && now >= a.ready_at => {
                a.ready_at = now + PLACE_COOLDOWN;
                self.dummy_send(srv, id, "MimicPointController", |_, _| {});
            }
            _ => {}
        }
    }

    /// Abilities whose OnKeyDown sends an empty command; the server checks them.
    pub(super) fn dummy_press(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener, key: Key, dt: f32) {
        if a.update(key, true, dt) == Edge::Down {
            self.dummy_send(srv, id, class, |_, _| {});
        }
    }

    /// Scp173TeleportAbility.Update; `flag` is _isAiming.
    fn update_dummy_blink(
        &mut self,
        srv: &mut Server,
        id: u32,
        class: &str,
        a: &mut Listener,
        dt: f32,
        rotation: UnitQuaternion<f32>,
    ) {
        a.update(Key::Zoom, true, dt);
        if !a.flag {
            a.flag = a.held;
            return;
        }
        if a.held {
            if !self.blink_aiming(id) {
                self.dummy_send(srv, id, class, |_, w| w.write_u8(scp173::AIMING));
            }
            return;
        }
        a.flag = false;
        match self.blink_destination(srv, id, rotation * Vector::z()) {
            Some((destination, distance)) => {
                let target = self.dummy_blink_target(srv, id, destination);
                self.dummy_send(srv, id, class, |world, w| {
                    w.write_u8(scp173::WANTS_TO_TELEPORT);
                    write_quaternion(w, rotation);
                    w.write_f32(distance + 0.1);
                    scp939::write_hub(world, w, target);
                });
            }
            None => self.dummy_send(srv, id, class, |_, w| w.write_u8(scp173::AIMING)),
        }
    }

    /// Scp3114Strangle.Update; `started` marks _clientTargetting and `delay` is
    /// _keyHoldingTime.
    fn update_dummy_strangle(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener, dt: f32) {
        let now = srv.local_time();
        let edge = a.update(Key::Zoom, true, dt);
        if edge == Edge::Up {
            a.delay = 0.;
            if a.started.take().is_some() && self.gripped(id).is_some() {
                self.dummy_send(srv, id, class, |_, _| {});
                return;
            }
        }
        if a.started.is_some() {
            match self.gripped(id).and_then(|target| self.camera(srv, target)) {
                // ClientUpdateTarget keeps looking at the victim.
                Some(victim) => self.dummy_look_at(srv, id, victim),
                None => a.started = None,
            }
            return;
        }
        if !a.held || !self.can_strangle(id, now) || a.delay >= STRANGLE_HOLD {
            return;
        }
        if let Some(target) = self.dummy_strangle(srv, id) {
            let position = |n| srv.identity(n).map_or([0.; 3], |i| i.position);
            let (there, at) = (position(target), position(id));
            a.started = Some(now);
            self.dummy_send(srv, id, class, |world, w| {
                scp939::write_hub(world, w, Some(target));
                world.write_relative_position(w, there);
                world.write_relative_position(w, at);
            });
        }
        a.delay += dt;
    }

    /// The target Scp939Motor and Scp953Motor report from GetFrameMove.
    pub(super) fn dummy_leap_target(&self, srv: &Server, id: u32, dt: f32) -> Option<(u32, Vector<f32>)> {
        let from = srv.identity(id)?.position;
        let step = self.movement.motors.get(&id)?.frame_move(&self.layout, from, dt.min(motor::MAX_FRAME_TIME));
        let from = Vector::from(from);
        let to = from + step;
        let down = Vector::y() * -super::combat::LEAP_RADIUS;
        let (mut nearest, mut result) = (f32::MAX, None);
        for (hub, position) in self.dummy_enemies(srv, id, 100.) {
            let touched = self.hitboxes(hub, position).is_some_and(|boxes| {
                [Vector::zeros(), down]
                    .iter()
                    .any(|s| !boxes.overlap_capsule(from + s, to + s, super::combat::LEAP_RADIUS).is_empty())
            });
            let sqr = (position - to).norm_squared();
            if touched && sqr < nearest {
                nearest = sqr;
                if !self.layout.scene.obstructed(position.into(), to.into(), ATTACK) {
                    result = Some((hub, position));
                }
            }
        }
        result
    }

    /// FpcMouseLook.LookAtDirection.
    fn dummy_look_at(&mut self, srv: &mut Server, id: u32, point: Vector<f32>) {
        let Some(camera) = self.camera(srv, id) else {
            return;
        };
        let d = point - camera;
        if d.norm_squared() > 1e-6 {
            let pitch = d.y.atan2(d.x.hypot(d.z)).to_degrees();
            self.set_dummy_look(id, pitch, d.x.atan2(d.z).to_degrees());
        }
    }
    /// FpcMouseLook.CurrentVertical and CurrentHorizontal.
    pub(crate) fn dummy_angles(&self, id: u32) -> Option<(f32, f32)> {
        let m = self.movement.motors.get(&id)?;
        Some((f32::from(m.look[1]) / 65535. * 176. - 88., m.yaw(&self.layout)))
    }
    pub(crate) fn set_dummy_look(&mut self, id: u32, vertical: f32, yaw: f32) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let local = self.layout.relative_yaw(m.reported.waypoint, yaw).rem_euclid(360.);
        let vertical = vertical.clamp(-88., 88.);
        m.look = [
            (local / 360. * 65535.).round_ties_even() as u16,
            ((vertical + 88.) / 176. * 65535.).round_ties_even() as u16,
        ];
    }
    /// FpcMouseLook dummy actions.
    pub(crate) fn turn_dummy(&mut self, id: u32, horizontal: f32, vertical: f32) {
        if let Some((pitch, yaw)) = self.dummy_angles(id) {
            self.set_dummy_look(id, pitch + vertical, yaw + horizontal);
        }
    }
    /// FpcMotor dummy actions: ReceivedPosition moves along the flat camera
    /// direction; `local` is (right, forward).
    pub(crate) fn walk_dummy(&mut self, srv: &Server, id: u32, local: [f32; 2]) {
        let (Some((pitch, yaw)), Some(at)) = (self.dummy_angles(id), srv.identity(id).map(|i| i.position)) else {
            return;
        };
        let (sin, cos) = yaw.to_radians().sin_cos();
        let [right, forward] = local;
        let to = [at[0] + right * cos + forward * sin, at[1], at[2] + forward * cos - right * sin];
        let Some(SpawnPoint { waypoint, relative, .. }) = self.layout.relative(to, 0.) else {
            return;
        };
        let m = self.movement.motors.get_mut(&id).unwrap();
        (m.reported.waypoint, m.reported.relative) = (waypoint, relative);
        m.has_report = true;
        self.set_dummy_look(id, pitch, yaw);
    }
    /// FpcJumpController dummy action: ForceJump(JumpSpeed).
    pub(crate) fn jump_dummy(&mut self, srv: &mut Server, id: u32, dt: f32) {
        if let Some(speed) = self.movement.motors.get(&id).map(|m| m.jump_speed()) {
            self.force_fpc_jump(srv, id, speed, dt);
        }
    }
}
