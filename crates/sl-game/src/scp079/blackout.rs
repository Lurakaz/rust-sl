//! Scp079BlackoutRoomAbility, Scp079BlackoutZoneAbility, Scp079PingAbility
//! and Scp079LandlinePhoneAbility.
use super::{NetworkReader, Recipients, Role, Server, World};
use crate::roles::Team;
use sl_plugin::{
    api::{Player, Room},
    math::Vec3,
    types::{FacilityZone, PingType},
};
use std::collections::VecDeque;

pub(super) const BLACKOUT_ROOM: &str = "Scp079BlackoutRoomAbility";
pub(super) const BLACKOUT_ZONE: &str = "Scp079BlackoutZoneAbility";
pub(super) const PING: &str = "Scp079PingAbility";
pub(super) const LANDLINE: &str = "Scp079LandlinePhoneAbility";

/// Scp079BlackoutRoomAbility prefab values.
const ROOM_CAPACITY_PER_TIER: [usize; 4] = [0, 1, 2, 3];
const ROOM_DURATION: f32 = 10.;
const ROOM_COOLDOWN: f64 = 17.;
const ROOM_COST: f32 = 40.;
const ROOM_SURFACE_COST: f32 = 80.;
/// Scp079BlackoutZoneAbility prefab values.
const ZONE_COST: f32 = 200.;
const ZONE_DURATION: f32 = 60.;
const ZONE_COOLDOWN: f64 = 120.;
const ZONE_MIN_TIER: usize = 4;
const ZONE_AVAILABLE: [u8; 3] = [1, 2, 3];
/// Scp079PingAbility prefab values and the IPingProcessor ranges in
/// PingProcessors order (generator, projectile, MicroHID, human, elevator,
/// door, default).
const PING_COST: f32 = 0.;
const PING_INSTANT_COOLDOWN: f64 = 0.5;
const PING_GROUP_COOLDOWN: f64 = 8.;
const PING_GROUP_SIZE: usize = 3;
const PING_RANGES: [f32; 7] = [90., 60., 60., 60., 60., 60., 60.];

/// `Dictionary<uint, double>` with .NET's slot reuse, so the RPC lists the
/// entries in the order a client would iterate them.
#[derive(Default)]
pub(crate) struct Cooldowns {
    slots: Vec<Option<(u32, f64)>>,
    free: Vec<usize>,
}
impl Cooldowns {
    fn get(&self, key: u32) -> Option<f64> {
        self.slots.iter().flatten().find(|e| e.0 == key).map(|e| e.1)
    }
    fn insert(&mut self, key: u32, value: f64) {
        if let Some(e) = self.slots.iter_mut().flatten().find(|e| e.0 == key) {
            e.1 = value;
        } else if let Some(i) = self.free.pop() {
            self.slots[i] = Some((key, value));
        } else {
            self.slots.push(Some((key, value)));
        }
    }
    /// RoomsOnCooldown: drops the expired entries and counts the rest.
    fn active(&mut self, now: f64) -> usize {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.is_some_and(|e| e.1 < now) {
                *slot = None;
                self.free.push(i);
            }
        }
        if self.slots.iter().all(Option::is_none) {
            // Dictionary.Remove resets the free list once it is empty.
            self.slots.clear();
            self.free.clear();
        }
        self.slots.iter().flatten().count()
    }
}

/// RateLimiter(instantCooldown, maxInputs, timeWindow).
#[derive(Default)]
pub(crate) struct RateLimiter {
    last: Option<f64>,
    inputs: VecDeque<f64>,
}
impl RateLimiter {
    fn all_ready(&mut self, now: f64) -> bool {
        if self.last.is_some_and(|t| now - t < PING_INSTANT_COOLDOWN) {
            return false;
        }
        if self.inputs.len() < PING_GROUP_SIZE {
            return true;
        }
        while self.inputs.front().is_some_and(|&t| now - t >= PING_GROUP_COOLDOWN) {
            self.inputs.pop_front();
        }
        self.inputs.len() < PING_GROUP_SIZE
    }
    fn register(&mut self, now: f64) {
        self.last = Some(now);
        self.inputs.push_back(now);
    }
}

fn flamingo_role(r: Role) -> bool {
    matches!(
        r,
        Role::Flamingo | Role::AlphaFlamingo | Role::ZombieFlamingo | Role::NtfFlamingo | Role::ChaosFlamingo
    )
}

impl World {
    pub(super) fn blackout_input(&mut self, srv: &mut Server, id: u32, class: &str, r: &mut NetworkReader<'_>) {
        match class {
            BLACKOUT_ROOM => self.blackout_room_cmd(srv, id),
            BLACKOUT_ZONE => {
                if let Ok(zone) = r.read_u8() {
                    self.blackout_zone_cmd(srv, id, zone)
                }
            }
            PING => self.ping_cmd(srv, id, r),
            LANDLINE => self.landline_cmd(srv, id, r),
            _ => {}
        }
    }

    /// Scp079BlackoutRoomAbility.ServerProcessCmd.
    fn blackout_room_cmd(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let pc = &self.computers[&id];
        let lost = pc.lost(now);
        let cam = self.layout.camera(pc.current);
        let controller = cam.and_then(|c| self.blackout_controller(c.room, c.position[1]));
        let cost = if cam.is_some_and(|c| c.zone == 4) {
            ROOM_SURFACE_COST
        } else {
            ROOM_COST
        };
        let capacity = ROOM_CAPACITY_PER_TIER[pc.tier().min(ROOM_CAPACITY_PER_TIER.len() - 1)];
        let aux = pc.aux.floor();
        let ready = controller.is_some_and(|i| {
            let (reference, _, enabled) = self.light_info(i);
            let pc = self.computers.get_mut(&id).unwrap();
            enabled
                && pc.blackouts.get(reference.net_id).is_none_or(|t| t - now <= 0.)
                && pc.blackouts.active(now) < capacity
                && aux >= cost
        });
        let player = Player(id);
        let mut dark = None;
        let controller = controller.filter(|&i| {
            let room = Room(self.light_info(i).1 as u32);
            ready && !lost && allowed!(self, srv, Scp079BlackingOutRoom { player, room })
        });
        let successful = match controller {
            Some(i) => {
                let (reference, room, _) = self.light_info(i);
                dark = Some(Room(room as u32));
                let pc = self.computers.get_mut(&id).unwrap();
                pc.aux = (pc.aux - cost).max(0.);
                pc.blackouts.insert(reference.net_id, now + ROOM_COOLDOWN);
                self.mark_room(id, room, now);
                self.flicker_controller(i, ROOM_DURATION);
                Some(reference)
            }
            None => None,
        };
        let pc = self.computers.get_mut(&id).unwrap();
        let count = pc.blackouts.active(now);
        let pc = &self.computers[&id];
        let to = if successful.is_some() {
            Recipients::Ready
        } else {
            Recipients::Owner
        };
        self.server_send_rpc(srv, id, BLACKOUT_ROOM, to, |w| {
            w.write_network_behaviour(successful);
            w.write_u8(count as u8);
            for &(key, value) in pc.blackouts.slots.iter().flatten() {
                w.write_u32(key);
                w.write_f64(value);
            }
        });
        if let Some(room) = dark {
            tell!(self, srv, Scp079BlackedOutRoom { player, room });
        }
    }

    /// Scp079BlackoutZoneAbility.ServerProcessCmd.
    fn blackout_zone_cmd(&mut self, srv: &mut Server, id: u32, zone: u8) {
        let now = srv.local_time();
        let pc = self.computers.get_mut(&id).unwrap();
        if pc.tier() < ZONE_MIN_TIER
            || !ZONE_AVAILABLE.contains(&zone)
            || !pc.zone_cooldown.is_ready(now)
            || pc.aux.floor() < ZONE_COST
        {
            return;
        }
        let player = Player(id);
        let named = FacilityZone::from_index(zone.into()).unwrap_or_default();
        if !allowed!(self, srv, Scp079BlackingOutZone { player, zone: named }) {
            return;
        }
        let pc = self.computers.get_mut(&id).unwrap();
        pc.zone_cooldown.trigger(now, ZONE_COOLDOWN);
        pc.aux = (pc.aux - ZONE_COST).max(0.);
        self.blackout_zone(zone, ZONE_DURATION);
        let pc = &self.computers[&id];
        self.server_send_rpc(srv, id, BLACKOUT_ZONE, Recipients::Ready, |w| {
            w.write_u8(zone);
            pc.zone_cooldown.write(w)
        });
        tell!(self, srv, Scp079BlackedOutZone { player, zone: named });
    }

    /// Scp079PingAbility.ServerProcessCmd: the ping is relayed to SCPs within
    /// the processor's range and to every spectator.
    fn ping_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let now = srv.local_time();
        let pc = self.computers.get_mut(&id).unwrap();
        if pc.aux < PING_COST || !pc.pings.all_ready(now) || pc.lost(now) {
            return;
        }
        let Ok(mut kind) = r.read_u8() else { return };
        if usize::from(kind) >= PING_RANGES.len() {
            return;
        }
        // RelativePosition: the waypoint, then 1/256 m axes unless it is zero.
        let Ok(mut waypoint) = r.read_u8() else { return };
        let mut raw = [0i16; 3];
        if waypoint != 0 {
            for v in &mut raw {
                let Ok(x) = r.read_i16() else { return };
                *v = x;
            }
        }
        let relative = raw.map(|v| f32::from(v) / 256.);
        let Ok(normal) = r.read_bytes(12) else { return };
        let mut point = self.layout.absolute(waypoint, relative).unwrap_or([0.; 3]);
        let player = Player(id);
        let position = Vec3::from(point);
        let ping = PingType::from_index(kind.into()).unwrap_or_default();
        let Some(asked) = ask!(self, srv, Scp079Pinging { player, position, ping }) else {
            return;
        };
        kind = asked.ping as u8;
        if asked.position != position {
            point = crate::plugins::point(asked.position);
            let moved = self.layout.relative(point, 0.).unwrap_or_default();
            waypoint = moved.waypoint;
            raw = moved.relative.map(|axis| (axis * 256.) as i16);
        }
        let range = PING_RANGES[usize::from(kind)].powi(2);
        let check = |hub: u32| {
            let Some(role) = self.current_role(hub).map(|r| r.role) else {
                return false;
            };
            let fpc_scp = (role.team() == Team::Scps && role != Role::Scp079) || flamingo_role(role);
            if !fpc_scp {
                return role.team() == Team::Scps || matches!(role, Role::Spectator | Role::Overwatch);
            }
            srv.identity(hub).is_some_and(|p| {
                let d: f32 = (0..3).map(|i| (p.position[i] - point[i]).powi(2)).sum();
                d < range
            })
        };
        let targets: Vec<u32> = self.hub_ids().into_iter().filter(|&h| check(h)).collect();
        self.server_send_rpc_where(srv, id, PING, |h| targets.contains(&h), |w| {
            w.write_u8(kind);
            w.write_u8(waypoint);
            if waypoint != 0 {
                raw.iter().for_each(|&v| w.write_i16(v));
            }
            w.write_bytes(normal)
        });
        let pc = self.computers.get_mut(&id).unwrap();
        pc.aux = (pc.aux - PING_COST).max(0.);
        pc.pings.register(now);
        tell!(self, srv, Scp079Pinged { player, position: asked.position, ping: asked.ping });
    }

    /// Scp079LandlinePhoneAbility.ValidateCameraInteraction: the phone's room,
    /// through its closest camera or one with an unobstructed line to it.
    fn camera_reaches_phone(&self, camera: u16, phone: usize) -> bool {
        let position = self.landlines.position(phone);
        let Some(cam) = self.layout.camera(camera) else {
            return false;
        };
        if self.layout.room_at(position) != Some(cam.room) {
            return false;
        }
        if self.layout.closest_camera(position, cam.room) == Some(camera) {
            return true;
        }
        let d: [f32; 3] = std::array::from_fn(|i| position[i] - cam.position[i]);
        let len = d.iter().map(|x| x * x).sum::<f32>().sqrt();
        let step = d.map(|x| if len > 1e-5 { x / len * 0.05 } else { 0. });
        !self.layout.scene.obstructed(
            std::array::from_fn(|i| cam.position[i] + step[i]),
            std::array::from_fn(|i| position[i] - step[i]),
            crate::layout::geometry::VISION,
        )
    }

    /// Scp079LandlinePhoneAbility.ServerProcessCmd.
    fn landline_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(requested) = r.read_network_behaviour() else {
            return;
        };
        let now = srv.local_time();
        let requested = self.landlines.find(requested);
        let pc = &self.computers[&id];
        let (camera, previous) = (pc.current, pc.phone);
        let phone = requested.filter(|&p| self.camera_reaches_phone(camera, p));
        self.computers.get_mut(&id).unwrap().phone = phone;
        // A null request hangs up the current phone.
        if let Some(p) = if requested.is_some() { phone } else { previous } {
            self.use_phone(p, now);
        }
        self.send_phone(srv, id);
    }

    fn send_phone(&self, srv: &mut Server, id: u32) {
        let phone = self.computers[&id].phone.and_then(|p| self.landlines.reference(p));
        self.server_send_rpc(srv, id, LANDLINE, Recipients::Ready, |w| w.write_network_behaviour(phone));
    }

    /// Scp079LandlinePhoneAbility's OnCameraChanged listener.
    pub(super) fn revalidate_phone(&mut self, srv: &mut Server, id: u32) {
        let pc = &self.computers[&id];
        if pc.phone.is_some_and(|p| !self.camera_reaches_phone(pc.current, p)) {
            self.computers.get_mut(&id).unwrap().phone = None;
            self.send_phone(srv, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    fn cmd(l: &mut Lobby, id: u32, class: &str, payload: Vec<u8>) {
        let index = l.world.subroutine_index(Role::Scp079, class).unwrap();
        l.world.process_subroutine(
            &mut l.server,
            id,
            Received { index, target: 0, role: Role::Scp079 as i8, payload },
        );
    }

    #[test]
    fn cooldown_dictionary_reuses_freed_slots_last_in_first_out() {
        let mut c = Cooldowns::default();
        c.insert(1, 5.);
        c.insert(2, 1.);
        c.insert(3, 2.);
        c.insert(4, 9.);
        assert_eq!(c.active(3.), 2);
        c.insert(5, 9.);
        c.insert(6, 9.);
        let order: Vec<u32> = c.slots.iter().flatten().map(|e| e.0).collect();
        assert_eq!(order, [1, 6, 5, 4]);
        assert_eq!(c.active(10.), 0);
        assert!(c.slots.is_empty());
    }

    #[test]
    fn ping_rate_limiter_allows_three_per_window() {
        let mut r = RateLimiter::default();
        assert!(r.all_ready(0.));
        r.register(0.);
        assert!(!r.all_ready(0.4));
        r.register(0.5);
        r.register(1.);
        assert!(!r.all_ready(1.6));
        assert!(r.all_ready(8.));
    }

    #[tokio::test]
    async fn room_blackout_costs_aux_and_starts_a_room_cooldown() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        l.set_role(a, Role::Scp079);
        let (cam, light) = (1..1000)
            .find_map(|n| {
                let c = l.world.layout.camera(n)?;
                (c.zone != 4)
                    .then(|| l.world.blackout_controller(c.room, c.position[1]))
                    .flatten()
                    .map(|i| (n, i))
            })
            .unwrap();
        let pc = l.world.computers.get_mut(&a).unwrap();
        pc.current = cam;
        pc.aux = 100.;
        l.drain();
        // Tier 0 has no capacity.
        cmd(&mut l, a, BLACKOUT_ROOM, vec![]);
        assert_eq!(l.world.computers[&a].aux, 100.);
        assert_eq!(l.outgoing(a, MESSAGE)[0][5..], [5, 0, 0, 0, 0, 0]);
        l.world.computers.get_mut(&a).unwrap().xp = 100;
        cmd(&mut l, a, BLACKOUT_ROOM, vec![]);
        assert_eq!(l.world.computers[&a].aux, 60.);
        let (reference, room, enabled) = l.world.light_info(light);
        assert!(!enabled);
        assert!(l.world.room_marked(a, room, l.server.local_time()));
        let msg = &l.outgoing(a, MESSAGE)[0];
        assert_eq!(msg[6..10], reference.net_id.to_le_bytes());
        assert_eq!(msg[10..12], [reference.component_index, 1]);
        assert_eq!(msg[12..16], reference.net_id.to_le_bytes());
        // The lights are already out.
        cmd(&mut l, a, BLACKOUT_ROOM, vec![]);
        assert_eq!(l.world.computers[&a].aux, 60.);
    }

    #[tokio::test]
    async fn zone_blackout_needs_the_last_tier() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        l.set_role(a, Role::Scp079);
        let pc = l.world.computers.get_mut(&a).unwrap();
        pc.xp = 520;
        pc.aux = 160.;
        cmd(&mut l, a, BLACKOUT_ZONE, vec![2]);
        assert_eq!(l.world.computers[&a].aux, 160.);
        let pc = l.world.computers.get_mut(&a).unwrap();
        pc.xp = 1020;
        pc.aux = 200.;
        cmd(&mut l, a, BLACKOUT_ZONE, vec![4]);
        assert_eq!(l.world.computers[&a].aux, 200.);
        l.drain();
        cmd(&mut l, a, BLACKOUT_ZONE, vec![2]);
        assert_eq!(l.world.computers[&a].aux, 0.);
        assert_eq!(l.outgoing(a, MESSAGE)[0][5..7], [17, 2]);
        let dark = (1..1000)
            .filter_map(|n| l.world.layout.camera(n))
            .filter(|c| c.zone == 2)
            .filter_map(|c| l.world.blackout_controller(c.room, c.position[1]))
            .filter(|&i| !l.world.light_info(i).2)
            .count();
        assert!(dark > 0);
        assert!(!l.world.computers[&a].zone_cooldown.is_ready(l.server.local_time()));
    }

    #[tokio::test]
    async fn pings_reach_nearby_scps_and_spectators() {
        let mut l = Lobby::new(3, Default::default()).await;
        let [a, b, c] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::Scp079);
        l.set_role(b, Role::Spectator);
        l.set_role(c, Role::Scp173);
        l.server.identity_mut(c).unwrap().position = [1000., 0., 1000.];
        l.drain();
        let mut payload = vec![6, 0];
        payload.extend([0u8; 12]);
        cmd(&mut l, a, PING, payload.clone());
        let mut expected = vec![14];
        expected.extend(&payload);
        assert_eq!(l.outgoing(b, MESSAGE)[0][5..], expected[..]);
        assert_eq!(l.outgoing(a, MESSAGE).len(), 1);
        assert!(l.outgoing(c, MESSAGE).is_empty());
        // The instant cooldown drops a second ping.
        cmd(&mut l, a, PING, payload.clone());
        assert!(l.outgoing(b, MESSAGE).is_empty());
        cmd(&mut l, a, PING, vec![7, 0]);
        assert!(l.outgoing(b, MESSAGE).is_empty());
        l.server.identity_mut(c).unwrap().position = [1., 0., 1.];
        l.world.computers.get_mut(&a).unwrap().pings = RateLimiter::default();
        cmd(&mut l, a, PING, payload);
        assert_eq!(l.outgoing(c, MESSAGE).len(), 1);
    }

    #[tokio::test]
    async fn landline_phones_answer_through_their_rooms_cameras() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        l.set_role(a, Role::Scp079);
        let position = l.world.landlines.position(0);
        let room = l.world.layout.room_at(position).unwrap();
        let camera = l.world.layout.closest_camera(position, room).unwrap();
        let phone = l.world.landlines.reference(0).unwrap();
        let mut request = phone.net_id.to_le_bytes().to_vec();
        request.push(phone.component_index);
        l.drain();
        // From another room.
        let other = (1..1000)
            .find(|&n| l.world.layout.camera(n).is_some_and(|c| c.room != room))
            .unwrap();
        l.world.computers.get_mut(&a).unwrap().current = other;
        cmd(&mut l, a, LANDLINE, request.clone());
        assert_eq!(l.outgoing(a, MESSAGE)[0][5..], [4, 0, 0, 0, 0]);
        l.world.computers.get_mut(&a).unwrap().current = camera;
        cmd(&mut l, a, LANDLINE, request.clone());
        assert_eq!(l.world.computer_phone(a), Some(0));
        assert_eq!(l.outgoing(a, MESSAGE)[0][6..], request[..]);
        // Switching to a camera elsewhere lets go of the phone.
        l.world.computers.get_mut(&a).unwrap().current = other;
        l.world.revalidate_phone(&mut l.server, a);
        assert_eq!(l.world.computer_phone(a), None);
    }
}
