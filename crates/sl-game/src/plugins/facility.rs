//! What plugins can do with the rooms and what is built into them.
use super::{
    player::{finite, point},
    Access,
};
use crate::layout::{
    doors::{damage, Kind},
    geometry::{Scene, MOVEMENT},
};
use rapier3d::prelude::{Ray, Vector};
use sl_plugin::{
    api::*,
    math::{Color, Quat, Vec3},
    types::*,
};

/// An object of the map that is still there, by its number.
fn index(id: u32, count: usize) -> Option<usize> {
    usize::try_from(id).ok().filter(|i| *i < count)
}

impl Access<'_> {
    fn at_door(&self, d: Door) -> Option<usize> {
        index(d.0, self.world.doors.len())
    }
    fn at_lift(&self, e: Elevator) -> Option<usize> {
        index(e.0, self.world.layout.elevators.len())
    }
    fn at_room(&self, r: Room) -> Option<usize> {
        index(r.0, self.world.layout.room_count())
    }
    fn at_generator(&self, g: Generator) -> Option<usize> {
        index(g.0, self.world.generator_count())
    }
    fn at_tesla(&self, t: Tesla) -> Option<usize> {
        index(t.0, self.world.teslas.gates.len())
    }
    fn at_window(&self, w: Window) -> Option<usize> {
        index(w.0, self.world.layout.scene.window_count())
    }
    pub(super) fn room_of(&self, position: [f32; 3]) -> Option<Room> {
        self.world.layout.room_at(position).map(|i| Room(i as u32))
    }
}

impl DoorHost for Access<'_> {
    fn exists(&mut self, d: Door) -> bool {
        self.at_door(d).is_some()
    }
    fn name(&mut self, d: Door) -> Option<String> {
        self.world.doors.name(self.at_door(d)?).map(Into::into)
    }
    fn kind(&mut self, d: Door) -> DoorKind {
        self.at_door(d).map_or(DoorKind::Breakable, |i| match self.world.doors.list[i].kind {
            Kind::Breakable => DoorKind::Breakable,
            Kind::Checkpoint => DoorKind::Checkpoint,
            Kind::Pryable => DoorKind::Gate,
            Kind::NonInteractable => DoorKind::NonInteractable,
            Kind::Dummy => DoorKind::Dummy,
        })
    }
    fn position(&mut self, d: Door) -> Vec3 {
        self.at_door(d).map(|i| self.world.door_position(i).into()).unwrap_or_default()
    }
    fn rooms(&mut self, d: Door) -> Vec<Room> {
        let rooms = self.at_door(d).map(|i| self.world.doors.list[i].rooms.iter());
        rooms.into_iter().flatten().map(|r| Room(*r as u32)).collect()
    }
    fn zone(&mut self, d: Door) -> FacilityZone {
        let zone = self.at_door(d).map(|i| self.world.doors.list[i].zone);
        zone.and_then(|z| FacilityZone::from_index(z.into())).unwrap_or_default()
    }
    fn is_open(&mut self, d: Door) -> bool {
        self.at_door(d).is_some_and(|i| self.world.doors.list[i].vars.target)
    }
    fn openness(&mut self, d: Door) -> f32 {
        self.at_door(d).map_or(0., |i| self.world.doors.exact(i))
    }
    fn set_open(&mut self, d: Door, open: bool) {
        if let Some(i) = self.at_door(d) {
            self.world.door_set_target(i, open);
        }
    }
    fn locks(&mut self, d: Door) -> DoorLock {
        self.at_door(d).map_or(DoorLock::NONE, |i| DoorLock(self.world.doors.list[i].vars.locks))
    }
    fn can_interact(&mut self, d: Door) -> bool {
        self.at_door(d).is_some_and(|i| self.world.doors.allow_interacting(i))
    }
    fn lock(&mut self, d: Door, reason: DoorLock) {
        if let Some(i) = self.at_door(d) {
            self.world.door_change_lock(i, reason.0, true);
        }
    }
    fn unlock(&mut self, d: Door, reason: DoorLock) {
        if let Some(i) = self.at_door(d) {
            self.world.door_change_lock(i, reason.0, false);
        }
    }
    fn permissions(&mut self, d: Door) -> DoorPermissions {
        self.at_door(d).map_or(DoorPermissions::NONE, |i| DoorPermissions(self.world.doors.list[i].policy.required))
    }
    fn needs_all_permissions(&mut self, d: Door) -> bool {
        self.at_door(d).is_some_and(|i| self.world.doors.list[i].policy.require_all)
    }
    fn set_permissions(&mut self, d: Door, permissions: DoorPermissions, need_all: bool) {
        if let Some(i) = self.at_door(d) {
            let policy = &mut self.world.doors.list[i].policy;
            (policy.required, policy.require_all) = (permissions.0, need_all);
        }
    }
    fn health(&mut self, d: Door) -> f32 {
        let door = self.at_door(d).map(|i| &self.world.doors.list[i]);
        door.filter(|d| d.kind == Kind::Breakable).map_or(0., |d| d.health.max(0.))
    }
    fn set_health(&mut self, d: Door, value: f32) {
        if let Some(i) = self.at_door(d) {
            self.world.doors.list[i].health = finite(value).max(0.);
        }
    }
    fn is_destroyed(&mut self, d: Door) -> bool {
        self.at_door(d).is_some_and(|i| self.world.doors.is_destroyed(i))
    }
    fn destroy(&mut self, d: Door) {
        if let Some(i) = self.at_door(d) {
            self.world.damage_door(self.srv, i, f32::MAX, damage::SERVER_COMMAND, None);
        }
    }
    fn repair(&mut self, d: Door) {
        if let Some(i) = self.at_door(d) {
            self.world.repair_door(self.srv, i);
        }
    }
    fn pry(&mut self, d: Door) {
        if let Some(i) = self.at_door(d) {
            let host = self.world.host.unwrap_or_default();
            self.world.try_pry_gate(self.srv, i, host);
        }
    }
    fn play_denied(&mut self, d: Door) {
        if let Some(i) = self.at_door(d) {
            let host = self.world.host.unwrap_or_default();
            self.world.permissions_denied(self.srv, i, host);
        }
    }
}

impl ElevatorHost for Access<'_> {
    fn exists(&mut self, e: Elevator) -> bool {
        self.at_lift(e).is_some()
    }
    fn group(&mut self, e: Elevator) -> ElevatorGroup {
        let group = self.at_lift(e).map(|i| self.world.layout.elevators[i].group);
        group.and_then(|g| ElevatorGroup::from_index(g as usize)).unwrap_or_default()
    }
    fn position(&mut self, e: Elevator) -> Vec3 {
        self.at_lift(e).map(|i| self.world.layout.elevators[i].position().into()).unwrap_or_default()
    }
    fn level(&mut self, e: Elevator) -> u32 {
        self.at_lift(e).map_or(0, |i| self.world.layout.elevators[i].level() as u32)
    }
    fn levels(&mut self, e: Elevator) -> u32 {
        self.at_lift(e).map_or(0, |i| self.world.layout.elevators[i].levels() as u32)
    }
    fn sequence(&mut self, e: Elevator) -> ElevatorSequence {
        let sequence = self.at_lift(e).map(|i| self.world.layout.elevators[i].sequence());
        sequence.and_then(|s| ElevatorSequence::from_index(s as usize)).unwrap_or_default()
    }
    fn is_ready(&mut self, e: Elevator) -> bool {
        self.at_lift(e).map(|i| &self.world.layout.elevators[i]).is_some_and(|c| c.at(c.level()))
    }
    fn send(&mut self, e: Elevator, level: u32) {
        if let Some(i) = self.at_lift(e) {
            if let Some(level) = index(level, self.world.layout.elevators[i].levels()) {
                self.world.queue_destination(i, level);
            }
        }
    }
    fn locks(&mut self, e: Elevator) -> DoorLock {
        self.at_lift(e).map_or(DoorLock::NONE, |i| DoorLock(self.world.layout.elevators[i].locks()))
    }
    fn lock(&mut self, e: Elevator, reason: DoorLock) {
        self.lock_lift(e, reason, true);
    }
    fn unlock(&mut self, e: Elevator, reason: DoorLock) {
        self.lock_lift(e, reason, false);
    }
}
impl Access<'_> {
    fn lock_lift(&mut self, e: Elevator, reason: DoorLock, lock: bool) {
        if let Some(i) = self.at_lift(e) {
            for level in 0..self.world.layout.elevators[i].levels() {
                self.world.lock_lift_stop(i, level, reason.0, lock);
            }
        }
    }
}

impl RoomHost for Access<'_> {
    fn exists(&mut self, r: Room) -> bool {
        self.at_room(r).is_some()
    }
    fn name(&mut self, r: Room) -> RoomName {
        let name = self.at_room(r).map(|i| self.world.layout.room_name(i));
        name.and_then(|n| RoomName::from_index(n.into())).unwrap_or_default()
    }
    fn shape(&mut self, r: Room) -> RoomShape {
        let shape = self.at_room(r).map(|i| self.world.layout.room_shape(i).0);
        shape.and_then(|s| RoomShape::from_index(s.into())).unwrap_or_default()
    }
    fn zone(&mut self, r: Room) -> FacilityZone {
        let zone = self.at_room(r).map(|i| self.world.layout.room_info(i).0);
        zone.and_then(|z| FacilityZone::from_index(z.into())).unwrap_or_default()
    }
    fn position(&mut self, r: Room) -> Vec3 {
        self.at_room(r).map(|i| self.world.layout.room_info(i).1.into()).unwrap_or_default()
    }
    fn rotation(&mut self, r: Room) -> Quat {
        self.at_room(r).map(|i| Quat::from_yaw(self.world.layout.room_shape(i).1)).unwrap_or_default()
    }
    fn doors(&mut self, r: Room) -> Vec<Door> {
        let doors = self.at_room(r).map(|i| self.world.doors_in_room(i));
        doors.into_iter().flatten().map(|d| Door(d as u32)).collect()
    }
    fn is_dark(&mut self, r: Room) -> bool {
        self.lights(r).into_iter().any(|l| !self.world.light_info(l).2)
    }
    fn black_out(&mut self, r: Room, seconds: f32) {
        for light in self.lights(r) {
            self.world.flicker_controller(light, finite(seconds));
        }
    }
    fn set_light_color(&mut self, r: Room, color: Option<Color>) {
        for light in self.lights(r) {
            self.world.set_light_color(light, tint(color));
        }
    }
}
/// RoomLightController.OverrideColor, where a clear colour changes nothing.
pub(super) fn tint(color: Option<Color>) -> [f32; 4] {
    color.map_or([0.; 4], |c| <[f32; 4]>::from(c).map(finite))
}
/// What [`tint`] was made from.
pub(super) fn tint_of(color: [f32; 4]) -> Option<Color> {
    (color != [0.; 4]).then(|| color.into())
}
impl Access<'_> {
    fn lights(&self, r: Room) -> Vec<usize> {
        (0..self.world.light_count()).filter(|&l| self.world.light_info(l).1 as u32 == r.0).collect()
    }
}

impl GeneratorHost for Access<'_> {
    fn exists(&mut self, g: Generator) -> bool {
        self.at_generator(g).is_some()
    }
    fn position(&mut self, g: Generator) -> Vec3 {
        let net = self.at_generator(g).map(|i| self.world.generator(i).net);
        net.and_then(|n| self.srv.identity(n)).map(|i| i.position.into()).unwrap_or_default()
    }
    fn room(&mut self, g: Generator) -> Option<Room> {
        self.at_generator(g)?;
        let position = GeneratorHost::position(self, g);
        self.room_of(position.into())
    }
    fn is_unlocked(&mut self, g: Generator) -> bool {
        self.at_generator(g).is_some_and(|i| self.world.generator(i).unlocked)
    }
    fn set_unlocked(&mut self, g: Generator, unlocked: bool) {
        if let Some(i) = self.at_generator(g) {
            self.world.change_generator(self.srv, i, |s| s.unlocked = unlocked);
        }
    }
    fn is_open(&mut self, g: Generator) -> bool {
        self.at_generator(g).is_some_and(|i| self.world.generator(i).open)
    }
    fn set_open(&mut self, g: Generator, open: bool) {
        if let Some(i) = self.at_generator(g) {
            self.world.change_generator(self.srv, i, |s| s.open = open);
        }
    }
    fn is_activating(&mut self, g: Generator) -> bool {
        self.at_generator(g).is_some_and(|i| self.world.generator(i).activating)
    }
    fn set_activating(&mut self, g: Generator, activating: bool) {
        if let Some(i) = self.at_generator(g) {
            self.world.change_generator(self.srv, i, |s| s.activating = activating);
        }
    }
    fn is_engaged(&mut self, g: Generator) -> bool {
        self.at_generator(g).is_some_and(|i| self.world.generator(i).engaged)
    }
    fn engage(&mut self, g: Generator) {
        if let Some(i) = self.at_generator(g).filter(|&i| !self.world.generator(i).engaged) {
            self.world.finish_generator(i);
        }
    }
    fn time_left(&mut self, g: Generator) -> f32 {
        self.at_generator(g).map_or(0., |i| self.world.generator(i).left)
    }
    fn set_time_left(&mut self, g: Generator, seconds: f32) {
        if let Some(i) = self.at_generator(g) {
            self.world.change_generator(self.srv, i, |s| s.left = finite(seconds));
        }
    }
}

impl TeslaHost for Access<'_> {
    fn exists(&mut self, t: Tesla) -> bool {
        self.at_tesla(t).is_some()
    }
    fn position(&mut self, t: Tesla) -> Vec3 {
        self.at_tesla(t).map(|i| self.world.teslas.gates[i].position.into()).unwrap_or_default()
    }
    fn room(&mut self, t: Tesla) -> Option<Room> {
        self.at_tesla(t).and_then(|i| self.room_of(self.world.teslas.gates[i].position))
    }
    fn is_shocking(&mut self, t: Tesla) -> bool {
        self.at_tesla(t).is_some_and(|i| self.world.teslas.gates[i].in_progress())
    }
    fn trigger(&mut self, t: Tesla) {
        if let Some(i) = self.at_tesla(t) {
            self.world.tesla_server_side_code(self.srv, i);
        }
    }
    fn disable(&mut self, t: Tesla, seconds: f32) {
        if let Some(i) = self.at_tesla(t) {
            self.world.set_tesla_inactive(i, finite(seconds).max(0.));
        }
    }
}

impl LockerHost for Access<'_> {
    fn exists(&mut self, l: Locker) -> bool {
        self.world.inventory.lockers.chambers(l.0 as usize).is_some()
    }
    fn position(&mut self, l: Locker) -> Vec3 {
        self.world.inventory.lockers.position(l.0 as usize).map(Into::into).unwrap_or_default()
    }
    fn room(&mut self, l: Locker) -> Option<Room> {
        self.room_of(self.world.inventory.lockers.position(l.0 as usize)?)
    }
    fn kind(&mut self, l: Locker) -> LockerKind {
        self.world.inventory.lockers.sort(l.0 as usize).unwrap_or_default()
    }
    fn chambers(&mut self, l: Locker) -> u32 {
        self.world.inventory.lockers.chambers(l.0 as usize).unwrap_or(0) as u32
    }
    fn is_open(&mut self, l: Locker, chamber: u32) -> bool {
        self.world.inventory.lockers.chamber(l.0 as usize, chamber as usize).is_some_and(|c| c.0)
    }
    fn set_open(&mut self, l: Locker, chamber: u32, open: bool) {
        self.world.open_chamber(self.srv, l.0 as usize, chamber as usize, open);
    }
    fn can_interact(&mut self, l: Locker, chamber: u32) -> bool {
        self.world.inventory.lockers.chamber_ready(l.0 as usize, chamber as usize)
    }
    fn play_denied(&mut self, l: Locker, chamber: u32) {
        self.world.deny_chamber(self.srv, l.0 as usize, chamber as usize);
    }
    fn permissions(&mut self, l: Locker, chamber: u32) -> DoorPermissions {
        let chamber = self.world.inventory.lockers.chamber(l.0 as usize, chamber as usize);
        chamber.map_or(DoorPermissions::NONE, |c| DoorPermissions(c.1))
    }
    fn contents(&mut self, l: Locker, chamber: u32) -> Vec<Pickup> {
        let Some((_, _, content)) = self.world.inventory.lockers.chamber(l.0 as usize, chamber as usize) else {
            return Vec::new();
        };
        let bodies = &self.world.inventory.pickups.bodies;
        content.into_iter().filter(|net| bodies.contains_key(net)).map(Pickup).collect()
    }
}

impl WindowHost for Access<'_> {
    fn exists(&mut self, w: Window) -> bool {
        self.at_window(w).is_some()
    }
    fn position(&mut self, w: Window) -> Vec3 {
        self.at_window(w).map(|i| self.world.layout.scene.window_center(i).into()).unwrap_or_default()
    }
    fn health(&mut self, w: Window) -> f32 {
        self.at_window(w).map_or(0., |i| self.world.window_health(i).max(0.))
    }
    fn is_broken(&mut self, w: Window) -> bool {
        self.at_window(w).is_some_and(|i| self.world.window_health(i) <= 0.)
    }
    fn damage(&mut self, w: Window, amount: f32) {
        if let Some(i) = self.at_window(w) {
            self.world.damage_window(self.srv, i, finite(amount), None);
        }
    }
}

impl CameraHost for Access<'_> {
    fn exists(&mut self, c: Camera) -> bool {
        self.view(c).is_some()
    }
    fn label(&mut self, c: Camera) -> String {
        let mut labels = self.world.layout.camera_labels();
        labels.find(|(_, id)| u32::from(*id) == c.0).map(|(label, _)| label.to_owned()).unwrap_or_default()
    }
    fn position(&mut self, c: Camera) -> Vec3 {
        self.view(c).map(|v| v.position.into()).unwrap_or_default()
    }
    fn room(&mut self, c: Camera) -> Option<Room> {
        self.view(c).map(|v| Room(v.room as u32))
    }
    fn users(&mut self, c: Camera) -> Vec<Player> {
        self.everyone().into_iter().filter(|p| self.world.current_camera(p.0).is_some_and(|v| u32::from(v) == c.0)).collect()
    }
}
impl Access<'_> {
    fn view(&self, c: Camera) -> Option<crate::layout::cameras::Camera> {
        self.world.layout.camera(u16::try_from(c.0).ok()?)
    }
}

impl RagdollHost for Access<'_> {
    fn exists(&mut self, r: Ragdoll) -> bool {
        self.world.deaths.ragdolls.contains_key(&r.0)
    }
    fn nickname(&mut self, r: Ragdoll) -> String {
        self.world.deaths.ragdolls.get(&r.0).and_then(|r| r.nickname.clone()).unwrap_or_default()
    }
    fn role(&mut self, r: Ragdoll) -> RoleTypeId {
        self.world.deaths.ragdolls.get(&r.0).map_or(RoleTypeId::None, |r| r.role)
    }
    fn position(&mut self, r: Ragdoll) -> Vec3 {
        let body = self.world.deaths.ragdolls.contains_key(&r.0);
        self.srv.identity(r.0).filter(|_| body).map(|i| i.position.into()).unwrap_or_default()
    }
    fn owner(&mut self, r: Ragdoll) -> Option<Player> {
        let hub = self.world.deaths.ragdolls.get(&r.0)?.hub;
        self.world.sessions.contains_key(&hub).then_some(Player(hub))
    }
    fn cause(&mut self, r: Ragdoll) -> DamageKind {
        let id = self.world.deaths.ragdolls.get(&r.0).map(|r| r.handler.kind.id());
        id.and_then(|i| DamageKind::from_index(i.into())).unwrap_or_default()
    }
    fn age(&mut self, r: Ragdoll) -> f32 {
        let now = self.srv.local_time();
        self.world.deaths.ragdolls.get(&r.0).map_or(0., |r| (now - r.creation) as f32)
    }
    fn destroy(&mut self, r: Ragdoll) {
        if self.world.deaths.ragdolls.contains_key(&r.0) {
            self.srv.destroy(r.0, self.world);
        }
    }
}

impl HazardHost for Access<'_> {
    fn exists(&mut self, h: Hazard) -> bool {
        self.world.hazard(h.0).is_some()
    }
    fn kind(&mut self, h: Hazard) -> HazardKind {
        self.world.hazard(h.0).map(|h| h.0).unwrap_or_default()
    }
    fn position(&mut self, h: Hazard) -> Vec3 {
        self.world.hazard(h.0).map(|h| h.1.into()).unwrap_or_default()
    }
    fn owner(&mut self, h: Hazard) -> Option<Player> {
        self.world.hazard(h.0)?.2.filter(|id| self.world.sessions.contains_key(id)).map(Player)
    }
    fn destroy(&mut self, h: Hazard) {
        self.world.destroy_hazard(self.srv, h.0);
    }
}

/// The first thing on the way that stops a player.
pub(super) fn raycast(scene: &Scene, from: Vec3, direction: Vec3, distance: f32) -> Option<RayHit> {
    let (from, distance) = (point(from), finite(distance).clamp(0., 10_000.));
    let direction = Vector::from(point(direction)).try_normalize(1e-6)?;
    let hit = scene.raycast_hit(from, direction * distance, MOVEMENT)?;
    let ray = Ray::new(from.into(), direction);
    Some(ray_hit(&ray, hit.distance, normal_of(scene, &ray, &hit)))
}
/// The direction a collider faces where a ray hit it.
pub(super) fn normal_of(scene: &Scene, ray: &Ray, hit: &sl_physics::Touch) -> Vector<f32> {
    let collider = &scene.colliders[hit.collider];
    let touch = collider.shape().cast_ray_and_get_normal(collider.position(), ray, hit.distance + 0.1, false);
    touch.map_or(-ray.dir, |t| t.normal)
}
pub(super) fn ray_hit(ray: &Ray, distance: f32, normal: Vector<f32>) -> RayHit {
    RayHit {
        position: <[f32; 3]>::from(ray.point_at(distance).coords).into(),
        normal: <[f32; 3]>::from(normal).into(),
        distance,
    }
}
