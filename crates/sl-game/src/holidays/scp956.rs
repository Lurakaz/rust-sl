//! Scp956Pinata: hunts humans who carry candy or ate from the SCP-559 cake.
use crate::{
    damage::{DamageHandler, Footprint, Kind, KILL},
    inventory::{effects::index::*, ItemType},
    layout::doors::Kind as DoorKind,
    state::Scp956Pinata,
    world::Component,
    World,
};
use rapier3d::{na::UnitQuaternion, prelude::Vector};
use sl_core::{Identity, Server, RELIABLE};
use sl_mirror::rpc::function_hash;

const ASSET: u32 = 2657863153;
const ATTACK_RPC: &str = "System.Void Scp956Pinata::RpcAttack()";
/// Serialized fields of the prefab, named after them.
const POSITION_LERP: f32 = 8.;
const ROTATION_LERP: f32 = 10.;
const APPEAR_SPEED: f32 = 5.;
const HEIGHT_TOLERANCE: f32 = 0.4;
const CHANGE_POSITION_COOLDOWN: f32 = 15.;
const HUNTING_TIME: f32 = 20.;
const PINATA_RADIUS: f32 = 0.5;
const DOOR_OFFSET: f32 = 0.75;
const RAYCAST_RANGE: f32 = 12.;
const RAYCAST_HEIGHT: f32 = 0.575;
const MIN_DISTANCE: f32 = 1.;
const FLOOR_HEIGHT: f32 = 0.9;
const TARGETTING_THICKNESS: f32 = 0.105;
const TARGETTING_RANGE: f32 = 10.;
const FLYING_SIN_INTENSITY: f32 = 0.15;
#[allow(clippy::approx_constant)] // The prefab holds 3.14.
const FLYING_SIN_SPEED: f32 = 3.14;
const SPAWNABLE_ZONES: [u8; 3] = [1, 2, 3];
/// Scp956Target.EffectReason.
const CHILD: u8 = 254;
pub(crate) const HAS_CANDY: u8 = 255;

pub(crate) struct Pinata {
    net: u32,
    /// The transform, which trails the SyncVars.
    at: Vector<f32>,
    rotation: UnitQuaternion<f32>,
    fade: f32,
    respawn: f32,
    sequence: f32,
    initial_rot: f32,
    spawn_pos: Vector<f32>,
    initial_pos: Vector<f32>,
    target: Option<u32>,
    attacked: bool,
    /// ActiveTargets.
    active: Vec<u32>,
}

fn yaw(degrees: f32) -> UnitQuaternion<f32> {
    UnitQuaternion::from_axis_angle(&Vector::y_axis(), degrees.to_radians())
}
/// Mathf.LerpAngle.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let delta = (b - a).rem_euclid(360.);
    a + if delta > 180. { delta - 360. } else { delta } * t.clamp(0., 1.)
}
fn random_sign() -> f32 {
    if crate::unity_random::stream().value() > 0.5 { 1. } else { -1. }
}

impl World {
    pub(super) fn spawn_pinata(&mut self, srv: &mut Server) {
        let Some((meta, _)) = crate::death::prefab_meta(ASSET) else {
            return;
        };
        let (at, rotation) = crate::facility::prefab_root(ASSET);
        self.layout.pending = Some(vec![Component::new(Scp956Pinata::default())]);
        let identity = Identity::new(ASSET, 0, meta).with_transform(at, rotation).named("SCP-956(Clone)");
        let net = srv.spawn(identity, None, self);
        self.holidays.pinata = Some(Pinata {
            net,
            at: at.into(),
            rotation: UnitQuaternion::identity(),
            fade: 0.,
            respawn: 0.,
            sequence: 0.,
            initial_rot: 0.,
            spawn_pos: Vector::zeros(),
            initial_pos: Vector::zeros(),
            target: None,
            attacked: false,
            active: Vec::new(),
        });
    }

    /// The SyncVar setters of Scp956Pinata.
    fn sync_pinata(&mut self, net: u32, change: impl FnOnce(&mut Scp956Pinata)) {
        let Some(old) = self.get::<Scp956Pinata>(net, 0).copied() else {
            return;
        };
        let mut new = old;
        change(&mut new);
        let dirty = u64::from(old.spawned != new.spawned)
            | u64::from(old.position != new.position) << 1
            | u64::from(old.rotation != new.rotation) << 2
            | u64::from(old.flying != new.flying) << 3
            | u64::from(old.carpincho != new.carpincho) << 4;
        if dirty != 0 {
            *self.edit::<Scp956Pinata>(net, 0, dirty) = new;
        }
    }

    /// Scp956Target.Enabled: Scp956Pinata.IsSpawned = true.
    pub(crate) fn pinata_targeted(&mut self) {
        if let Some(net) = self.holidays.pinata.as_ref().map(|p| p.net) {
            self.sync_pinata(net, |p| p.spawned = true);
        }
    }

    /// Scp956Pinata.Update.
    pub(crate) fn update_pinata(&mut self, srv: &mut Server, dt: f32) {
        let Some(mut pinata) = self.holidays.pinata.take() else {
            return;
        };
        let vars = self.get::<Scp956Pinata>(pinata.net, 0).copied().unwrap_or_default();
        // UpdateVisual turns the model at once while it appears or leaves.
        let fade = (pinata.fade + if vars.spawned { dt } else { -dt } * APPEAR_SPEED).clamp(0., 1.);
        if fade != pinata.fade {
            pinata.fade = fade;
            pinata.rotation = yaw(vars.rotation);
        }
        self.pinata_ai(srv, &mut pinata, dt);
        // UpdatePos.
        let vars = self.get::<Scp956Pinata>(pinata.net, 0).copied().unwrap_or_default();
        let mut goal = Vector::from(vars.position);
        if vars.flying {
            goal.y += (self.uptime * FLYING_SIN_SPEED).sin() * FLYING_SIN_INTENSITY;
        }
        pinata.at = pinata.at.lerp(&goal, (dt * POSITION_LERP).clamp(0., 1.));
        pinata.rotation = pinata.rotation.nlerp(&yaw(vars.rotation), (dt * ROTATION_LERP).clamp(0., 1.));
        if let Some(identity) = srv.identity_mut(pinata.net) {
            identity.position = pinata.at.into();
            identity.rotation = pinata.rotation.coords.into();
        }
        self.holidays.pinata = Some(pinata);
    }

    /// Scp956Pinata.UpdateAi.
    fn pinata_ai(&mut self, srv: &mut Server, pinata: &mut Pinata, dt: f32) {
        let net = pinata.net;
        pinata.respawn -= dt;
        let vars = self.get::<Scp956Pinata>(net, 0).copied().unwrap_or_default();
        if !vars.spawned && !self.holidays.gift_spawned {
            if pinata.respawn > 0. {
                return;
            }
            let Some(position) = self.pinata_spawn_position(srv) else {
                pinata.respawn = CHANGE_POSITION_COOLDOWN;
                return;
            };
            let (carpincho, rotation) = {
                let mut random = crate::unity_random::stream();
                (random.int(0, 255) as u8, random.value() * 360.)
            };
            pinata.spawn_pos = position;
            self.sync_pinata(net, |p| {
                *p = Scp956Pinata { spawned: true, position: position.into(), rotation, flying: false, carpincho }
            });
            pinata.respawn = HUNTING_TIME;
            return;
        }
        for id in self.hub_ids() {
            let reason = self.pinata_reason(id).filter(|_| self.pinata_sees(srv, pinata.at, id));
            let known = pinata.active.contains(&id);
            match reason {
                Some(reason) => {
                    if !known {
                        pinata.active.push(id);
                    }
                    if self.effect(id, SCP956_TARGET) != reason {
                        self.set_effect_intensity(id, SCP956_TARGET, reason);
                    }
                    pinata.respawn = HUNTING_TIME;
                }
                None if known => {
                    pinata.active.retain(|&v| v != id);
                    self.server_set_effect(id, SCP956_TARGET, 0);
                }
                None => {}
            }
        }
        let hubs = self.hub_ids();
        pinata.active.retain(|id| hubs.contains(id));
        if pinata.respawn < 0. {
            // TryDespawn.
            if !self.anyone_near_pinata(srv, pinata.at) {
                self.sync_pinata(net, |p| p.spawned = false);
                pinata.respawn = CHANGE_POSITION_COOLDOWN;
            }
            return;
        }
        let position = |id: u32| srv.identity(id).map(|i| Vector::from(i.position));
        pinata.target = pinata.target.filter(|id| pinata.active.contains(id) && self.pinata_reason(*id).is_some());
        if pinata.target.is_none() {
            let mut nearest = f32::MAX;
            for &id in pinata.active.iter().filter(|&&id| self.caught_by_pinata(id)) {
                let distance = position(id).map_or(f32::MAX, |p| (p - pinata.at).norm_squared());
                if distance <= nearest {
                    (pinata.target, nearest) = (Some(id), distance);
                }
            }
            if pinata.target.is_none() {
                return;
            }
            pinata.sequence = 0.;
            pinata.initial_rot = vars.rotation;
            pinata.initial_pos = vars.position.into();
            pinata.attacked = false;
        }
        let Some((target, at)) = pinata.target.and_then(|id| Some((id, position(id)?))) else {
            return;
        };
        pinata.sequence += dt;
        let direction = (at - pinata.at).try_normalize(1e-5).unwrap_or_default();
        let angle = direction.z.clamp(-1., 1.).acos().to_degrees() * if direction.x >= 0. { 1. } else { -1. };
        let rotation = lerp_angle(pinata.initial_rot, angle, (pinata.sequence - 1.) / 4.);
        self.sync_pinata(net, |p| p.rotation = rotation);
        if pinata.sequence < 6. {
            return;
        }
        let mut forward = pinata.rotation * Vector::z();
        forward.y = 0.;
        let mut goal = at - forward.try_normalize(1e-5).unwrap_or_default();
        let flying = (pinata.spawn_pos.y - at.y).abs() >= HEIGHT_TOLERANCE;
        goal.y = if flying { at.y } else { pinata.spawn_pos.y };
        let step = pinata.initial_pos.lerp(&goal, ((pinata.sequence - 6.) / 7.).clamp(0., 1.));
        self.sync_pinata(net, |p| (p.position, p.flying) = (step.into(), flying));
        if pinata.sequence < 13.3 {
            return;
        }
        if !pinata.attacked {
            srv.send_rpc(net, 0, function_hash(ATTACK_RPC), &[], RELIABLE, true);
            pinata.attacked = true;
        }
        if pinata.sequence >= 13.5 {
            // Scp956DamageHandler(direction).
            let velocity = ((direction * 3. + Vector::y()) * 9.).into();
            self.deal_damage(srv, target, DamageHandler::new(Kind::Scp956 { velocity }, KILL, Footprint::default()));
            pinata.target = None;
        }
    }

    /// Scp956Pinata.SpawnBehindTarget, after Naughty let go of everybody else.
    pub(crate) fn pinata_behind(&mut self, srv: &Server, target: u32) {
        let Some(mut pinata) = self.holidays.pinata.take() else {
            return;
        };
        for id in self.hub_ids() {
            self.server_set_effect(id, SCP956_TARGET, 0);
        }
        if let Some(identity) = srv.identity(target) {
            self.set_effect_intensity(target, SCP956_TARGET, CHILD);
            let [x, y, z, w] = identity.rotation;
            let facing = UnitQuaternion::new_normalize(rapier3d::na::Quaternion::new(w, x, y, z));
            let behind = Vector::from(identity.position) - facing * Vector::z() * 2.;
            let rotation = crate::unity_random::stream().value() * 360.;
            pinata.active = vec![target];
            pinata.target = Some(target);
            pinata.respawn = HUNTING_TIME;
            (pinata.spawn_pos, pinata.initial_pos, pinata.initial_rot) = (behind, behind, rotation);
            pinata.attacked = false;
            self.sync_pinata(pinata.net, |p| (p.spawned, p.position, p.rotation) = (true, behind.into(), rotation));
            self.holidays.gift_spawned = true;
        }
        self.holidays.pinata = Some(pinata);
    }

    /// Scp956Pinata.CheckSpawnCondition.
    fn pinata_reason(&self, id: u32) -> Option<u8> {
        if !self.current_role(id).is_some_and(|r| r.role.is_human()) {
            return None;
        }
        if self.effect(id, SCP559) != 0 {
            return Some(CHILD);
        }
        let candy = self.inventory(id).is_some_and(|inv| inv.items.iter().any(|(_, i)| i.kind == ItemType::SCP330));
        candy.then_some(HAS_CANDY)
    }

    /// Scp956Pinata.CheckPlayer.
    fn pinata_sees(&self, srv: &Server, from: Vector<f32>, id: u32) -> bool {
        srv.identity(id).is_some_and(|i| {
            (Vector::from(i.position) - from).norm_squared() <= TARGETTING_RANGE * TARGETTING_RANGE
                && self.pinata_visible(from, i.position)
                && !self.layout.inside_lift(i.position)
        })
    }

    /// Scp956Pinata.CheckVisibility.
    fn pinata_visible(&self, from: Vector<f32>, to: [f32; 3]) -> bool {
        !self.layout.scene.check_capsule(from.into(), to, TARGETTING_THICKNESS)
    }
    fn anyone_near_pinata(&self, srv: &Server, at: Vector<f32>) -> bool {
        let sees = |id: &u32| {
            self.movement.active(*id) && srv.identity(*id).is_some_and(|i| self.pinata_visible(at, i.position))
        };
        self.hub_ids().iter().any(sees)
    }

    /// Scp956Pinata.TryGetSpawnPos: beside a door of the zone with most cake
    /// eaters, out of everybody's sight.
    fn pinata_spawn_position(&self, srv: &Server) -> Option<Vector<f32>> {
        let mut zones: Vec<(u8, usize)> = Vec::new();
        for id in self.hub_ids() {
            if self.pinata_reason(id) != Some(CHILD) {
                continue;
            }
            let zone = srv.identity(id).and_then(|i| self.layout.room_zone(i.position));
            let Some(zone) = zone.filter(|z| SPAWNABLE_ZONES.contains(z)) else {
                continue;
            };
            match zones.iter_mut().find(|z| z.0 == zone) {
                Some(known) => known.1 += 1,
                None => zones.push((zone, 1)),
            }
        }
        let zone = zones.into_iter().max_by_key(|z| z.1)?.0;
        let near = |d: &&crate::layout::doors::Door| d.kind == DoorKind::Breakable && d.zones.first() == Some(&zone);
        let mut doors: Vec<_> = self.doors.list.iter().filter(near).map(|d| (d.position.coords, d.forward)).collect();
        while !doors.is_empty() {
            let (door, forward) = doors.remove(crate::unity_random::stream().index(doors.len()));
            let start = door + forward * (DOOR_OFFSET * random_sign()) + Vector::y() * RAYCAST_HEIGHT;
            let side = Vector::y().cross(&forward) * random_sign();
            let mask = crate::layout::geometry::MOVEMENT as u32;
            let hit = self.layout.scene.sphere_cast(start.into(), PINATA_RADIUS, side * RAYCAST_RANGE, mask);
            let Some(hit) = hit.filter(|h| h.distance >= MIN_DISTANCE) else {
                continue;
            };
            // The sphere's center where it stopped, at a fixed height.
            let mut position = start + side * hit.distance;
            position.y = door.y + FLOOR_HEIGHT;
            if !self.anyone_near_pinata(srv, position) {
                return Some(position);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId as Role, test_support::Lobby};

    /// The piñata two meters from a Class-D in the open, already spawned.
    async fn hunt() -> (Lobby, u32, u32) {
        let mut l = Lobby::christmas(1, 53845).await;
        let a = l.players[0];
        l.set_role(a, Role::ClassD);
        // High above the facility nothing blocks the view.
        let at = [0., 2000., 0.];
        l.server.identity_mut(a).unwrap().position = at;
        let net = l.world.holidays.pinata.as_ref().unwrap().net;
        let spot = Vector::new(0., 2000., 4.);
        let pinata = l.world.holidays.pinata.as_mut().unwrap();
        (pinata.at, pinata.spawn_pos, pinata.respawn) = (spot, spot, HUNTING_TIME);
        l.world.sync_pinata(net, |p| (p.spawned, p.position) = (true, spot.into()));
        (l, a, net)
    }
    /// Frames of the effects and the piñata, with the victim held in place.
    fn run(l: &mut Lobby, seconds: f32) {
        for _ in 0..(seconds * 20.).round() as usize {
            l.world.update_item_effects(&mut l.server, 0.05);
            l.world.update_pinata(&mut l.server, 0.05);
        }
    }

    #[tokio::test]
    async fn candy_owners_are_caught_and_killed() {
        let (mut l, a, net) = hunt().await;
        run(&mut l, 0.5);
        assert_eq!(l.world.effect(a, SCP956_TARGET), 0);
        l.world.server_add_item(&mut l.server, a, ItemType::SCP330).unwrap();
        let radio = l.world.server_add_item(&mut l.server, a, ItemType::Radio).unwrap();
        l.world.server_select_item(&mut l.server, a, radio);
        run(&mut l, 9.);
        assert_eq!(l.world.effect(a, SCP956_TARGET), HAS_CANDY);
        assert!(!l.world.caught_by_pinata(a) && !l.world.has_block(a, crate::blockers::blocked::GENERAL));
        run(&mut l, 1.5);
        assert!(l.world.caught_by_pinata(a) && l.world.has_block(a, crate::blockers::blocked::GENERAL));
        assert_eq!(l.world.held_serial(a), 0);
        // One second still, four to turn, seven to reach a meter from the target.
        l.drain();
        run(&mut l, 12.6);
        let vars = *l.world.get::<Scp956Pinata>(net, 0).unwrap();
        assert!((Vector::from(vars.position) - Vector::new(0., 2000., 1.)).norm() < 0.2, "{:?}", vars.position);
        assert!(!vars.flying && l.world.current_role(a).unwrap().role == Role::ClassD);
        run(&mut l, 2.);
        assert_eq!(l.world.current_role(a).unwrap().role, Role::Spectator);
        run(&mut l, 0.1);
        assert_eq!(l.world.effect(a, SCP956_TARGET), 0);
        // Nobody left to hunt.
        run(&mut l, 21.);
        assert!(!l.world.get::<Scp956Pinata>(net, 0).unwrap().spawned);
    }

    #[tokio::test]
    async fn cake_eaters_are_caught_sooner_and_escape_out_of_sight() {
        let (mut l, a, _) = hunt().await;
        l.world.server_set_effect(a, SCP559, 1);
        run(&mut l, 2.1);
        assert_eq!(l.world.effect(a, SCP956_TARGET), CHILD);
        assert!(!l.world.caught_by_pinata(a));
        run(&mut l, 0.3);
        assert!(l.world.caught_by_pinata(a));
        l.server.identity_mut(a).unwrap().position = [0., 2000., -7.];
        run(&mut l, 0.2);
        assert_eq!(l.world.effect(a, SCP956_TARGET), 0);
        assert!(!l.world.caught_by_pinata(a) && !l.world.has_block(a, crate::blockers::blocked::GENERAL));
    }

    #[tokio::test]
    async fn spawns_unseen_beside_a_door_of_the_eaters_zone() {
        let mut l = Lobby::christmas(1, 53845).await;
        let a = l.players[0];
        let net = l.world.holidays.pinata.as_ref().unwrap().net;
        l.set_role(a, Role::ClassD);
        let (room, zone) = (0..l.world.layout.room_count())
            .map(|r| (r, l.world.layout.zone_of(r)))
            .find(|&(r, z)| z == 1 && l.world.layout.cake_spawnpoint(r).is_some())
            .unwrap();
        l.server.identity_mut(a).unwrap().position = l.world.layout.cake_spawnpoint(room).unwrap().0;
        l.world.update_pinata(&mut l.server, 0.1);
        assert!(!l.world.get::<Scp956Pinata>(net, 0).unwrap().spawned);
        l.world.server_set_effect(a, SCP559, 1);
        l.world.update_pinata(&mut l.server, 14.);
        assert!(!l.world.get::<Scp956Pinata>(net, 0).unwrap().spawned);
        l.world.update_pinata(&mut l.server, 1.1);
        let vars = *l.world.get::<Scp956Pinata>(net, 0).unwrap();
        assert!(vars.spawned);
        assert_eq!(l.world.layout.room_zone(vars.position), Some(zone));
        assert!(!l.world.anyone_near_pinata(&l.server, vars.position.into()));
    }

    #[tokio::test]
    async fn the_gift_only_haunts_those_who_have_candy() {
        let (mut l, a, net) = hunt().await;
        l.world.sync_pinata(net, |p| p.spawned = false);
        l.world.pinata_behind(&l.server, a);
        assert_eq!(l.world.effect(a, SCP956_TARGET), CHILD);
        let vars = *l.world.get::<Scp956Pinata>(net, 0).unwrap();
        let at = Vector::from(l.server.identity(a).unwrap().position);
        assert!(vars.spawned && ((Vector::from(vars.position) - at).norm() - 2.).abs() < 1e-3);
        // UpdateAi drops a target without candy or cake at once.
        l.world.update_pinata(&mut l.server, 0.05);
        assert_eq!(l.world.effect(a, SCP956_TARGET), 0);
        // _hasBeenGiftSpawned outlives the round.
        l.world.reset_round();
        assert!(l.world.holidays.gift_spawned);
    }

    #[test]
    fn angles_turn_the_short_way() {
        assert_eq!(lerp_angle(350., 10., 0.5), 360.);
        assert_eq!(lerp_angle(10., -90., 2.), -90.);
        assert_eq!(lerp_angle(10., 90., -1.), 10.);
    }
}
