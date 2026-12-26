//! Scp079MapToggler, Scp079ScannerMenuToggler, Scp079ScannerTeamFilterSelector,
//! Scp079ScannerZoneSelector and Scp079ScannerTracker with its
//! Scp079ScannerSequence and Scp079ScannerTrackedPlayer.
use super::{NetworkReader, Recipients, Role, Server, World};
use crate::roles::Team;
use sl_core::ConnId;
use sl_mirror::NetworkWriter;
use sl_plugin::api::Player;

pub(super) const MAP: &str = "Scp079MapToggler";
pub(super) const SCANNER_MENU: &str = "Scp079ScannerMenuToggler";
pub(super) const TEAMS: &str = "Scp079ScannerTeamFilterSelector";
pub(super) const ZONES: &str = "Scp079ScannerZoneSelector";
pub(super) const TRACKER: &str = "Scp079ScannerTracker";

/// Scp079ScannerMenuToggler._minimalTierIndex.
const SCANNER_MIN_TIER: usize = 3;
/// Scp079ScannerTeamFilterSelector._availableFilters.
pub(super) const TEAM_FILTERS: [Team; 4] = [Team::ClassD, Team::Scientists, Team::FoundationForces, Team::ChaosInsurgency];
/// Scp079ScannerSequence constants.
const COUNTDOWN: f32 = 20.;
const ADD_ZONES_PENALTY: f64 = 4.;
const SCANNING_TIME: f64 = 3.2f32 as f64;
const SCANNED_DURATION: f32 = 7.5;
/// Scp079ScannerTracker prefab values.
const MAX_CAMPING_TIME: f64 = 15.;
const AREA_BASELINE_RADIUS: f32 = 10.;
const AREA_ADDITIVE_RADIUS: f32 = 40.;
/// Scp079ScannerTrackedPlayer.EnemyProxSqr.
const ENEMY_PROX_SQR: f32 = 22500.;
/// Scp079ScannerTracker.InitialTrackerSize.
pub(super) const TRACKER_SIZE: usize = 32;
/// FacilityZone.Other.
const ZONE_OTHER: u8 = 5;
/// PlayerEffectsController index of Scanned.
const SCANNED: usize = 37;

/// TrackerMessage.
const SCANNER_DISABLED: u8 = 1;
const SCAN_TIME_SYNC: u8 = 2;
const SCAN_NO_RESULTS: u8 = 3;
const SCAN_SUCCESSFUL: u8 = 4;

/// ScanSequenceStep.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    #[default]
    Init,
    CountingDown,
    FindNewTarget,
    FailedCooldown,
    UpdateTarget,
}

/// Scp079ScannerTrackedPlayer.
#[derive(Clone, Copy)]
pub(crate) struct Tracked {
    hub: u32,
    reset_time: f64,
    center: [f32; 3],
    camping: bool,
    last_zone: u8,
}

/// Scp079ScannerSequence state.
#[derive(Default)]
pub(crate) struct Sequence {
    step: Step,
    countdown: f32,
    prev_zones: usize,
    detected: usize,
    next_scan: f64,
    complete: f64,
    was_enabled: bool,
    teams: [bool; 4],
    zones: [bool; 6],
    message: u8,
    /// Scp079ScannerTracker.TrackedPlayers with their free slots.
    pub(super) tracked: Vec<Option<Tracked>>,
    last_refreshed: usize,
}

/// HumanRole: every human role except the drivable chaos car.
fn human_role(r: Role) -> bool {
    r.is_human() && r != Role::DrivableChaosCar
}

/// NetworkWriterExtensions.WriteBoolArray.
pub(crate) fn write_bools(w: &mut NetworkWriter, values: &[bool]) {
    for chunk in values.chunks(8) {
        w.write_u8(chunk.iter().enumerate().fold(0, |b, (i, &v)| b | (u8::from(v) << i)));
    }
}
/// NetworkReaderExtensions.ReadBoolArray into an existing array.
fn read_bools(r: &mut NetworkReader<'_>, values: &mut [bool]) -> bool {
    let mut b = 0;
    for (i, v) in values.iter_mut().enumerate() {
        if i % 8 == 0 {
            let Ok(x) = r.read_u8() else { return false };
            b = x;
        }
        *v = b & (1 << (i % 8)) != 0;
    }
    true
}

impl World {
    pub(super) fn scanner_input(&mut self, srv: &mut Server, id: u32, class: &str, r: &mut NetworkReader<'_>) {
        let pc = self.computers.get_mut(&id).unwrap();
        match class {
            MAP => {
                // Scp079MapToggler.ServerProcessCmd: the GUI sync vars follow an open map.
                if r.remaining() > 0 {
                    let Ok(v) = r.read_vector3() else { return };
                    pc.map = Some(v);
                    let targets = self.spectator_hubs();
                    self.server_send_rpc_where(srv, id, MAP, |h| targets.contains(&h), |w| {
                        w.write_bool(true);
                        w.write_vector3(v)
                    });
                } else {
                    pc.map = None;
                    self.server_send_rpc_where(srv, id, MAP, |h| h != id, |w| w.write_bool(false));
                }
            }
            SCANNER_MENU => {
                let Ok(open) = r.read_bool() else { return };
                pc.scanner_open = open;
                self.server_send_rpc(srv, id, class, Recipients::Ready, |w| w.write_bool(open));
            }
            TEAMS => {
                if !read_bools(r, &mut pc.teams) {
                    return;
                }
                let teams = pc.teams;
                self.server_send_rpc(srv, id, class, Recipients::Ready, |w| write_bools(w, &teams));
            }
            ZONES => {
                if !read_bools(r, &mut pc.zones) {
                    return;
                }
                let zones = pc.zones;
                self.server_send_rpc(srv, id, class, Recipients::Ready, |w| write_bools(w, &zones));
            }
            _ => {}
        }
    }

    fn spectator_hubs(&self) -> Vec<u32> {
        self.hub_ids()
            .into_iter()
            .filter(|&h| {
                self.current_role(h)
                    .is_some_and(|r| matches!(r.role, Role::Spectator | Role::Overwatch))
            })
            .collect()
    }

    /// ReferenceHub.OnPlayerAdded for the toggle menus.
    pub(super) fn sync_menus(&self, srv: &mut Server, id: u32, conn: ConnId) {
        let Some(pc) = self.computers.get(&id) else { return };
        let to = Recipients::Conn(conn);
        self.server_send_rpc(srv, id, MAP, to, |w| {
            w.write_bool(pc.map.is_some());
            if let Some(v) = pc.map {
                w.write_vector3(v)
            }
        });
        self.server_send_rpc(srv, id, SCANNER_MENU, to, |w| w.write_bool(pc.scanner_open));
        let phone = pc.phone.and_then(|p| self.landlines.reference(p));
        self.server_send_rpc(srv, id, super::blackout::LANDLINE, to, |w| w.write_network_behaviour(phone));
    }

    /// Scp079ScannerTracker.SpawnObject: every current human is tracked.
    pub(super) fn start_scanner(&mut self, srv: &Server, id: u32) {
        for hub in self.hub_ids() {
            if self.current_role(hub).is_some_and(|r| human_role(r.role)) {
                self.track_human(srv, id, hub);
            }
        }
    }

    fn track_human(&mut self, srv: &Server, id: u32, hub: u32) {
        let center = srv.identity(hub).map_or([0.; 3], |p| p.position);
        let entry = Tracked {
            hub,
            reset_time: srv.local_time(),
            center,
            camping: false,
            last_zone: 0,
        };
        let tracked = &mut self.computers.get_mut(&id).unwrap().scanner.tracked;
        match tracked.iter_mut().find(|t| t.is_none()) {
            Some(slot) => *slot = Some(entry),
            None => {
                // Array.Resize grows by InitialTrackerSize.
                let len = tracked.len();
                tracked.resize(len + TRACKER_SIZE, None);
                tracked[len] = Some(entry);
            }
        }
    }

    /// Scp079ScannerTracker.OnRoleChanged for every instance.
    pub(crate) fn scanner_role_changed(&mut self, srv: &Server, hub: u32, prev: Role, cur: Role) {
        if human_role(prev) {
            self.scanner_untrack(hub);
        }
        if human_role(cur) {
            let owners: Vec<u32> = self.computers.keys().copied().collect();
            for id in owners {
                self.track_human(srv, id, hub);
            }
        }
    }

    /// Scp079ScannerTracker.RemoveTarget on every instance.
    pub(super) fn scanner_untrack(&mut self, hub: u32) {
        for pc in self.computers.values_mut() {
            if let Some(slot) = pc.scanner.tracked.iter_mut().find(|t| t.is_some_and(|t| t.hub == hub)) {
                *slot = None;
            }
        }
    }

    fn scanning_possible(&self, id: u32) -> bool {
        let pc = &self.computers[&id];
        pc.tier() >= SCANNER_MIN_TIER && pc.zones.iter().any(|&z| z) && pc.teams.iter().any(|&t| t)
    }

    /// Scp079ScannerTracker.Update on the server.
    pub(super) fn tick_scanner(&mut self, srv: &mut Server, id: u32) {
        self.refresh_tracked(srv, id);
        let player = Player(id);
        if self.computers[&id].scanner.step == Step::FindNewTarget {
            tell!(self, srv, Scp079StartedScan { player });
        }
        let message = self.update_scan(srv, id);
        if message != 0 {
            self.computers.get_mut(&id).unwrap().scanner.message = message;
            self.send_tracker(srv, id);
        }
        if matches!(message, SCAN_NO_RESULTS | SCAN_SUCCESSFUL) {
            let s = &self.computers[&id].scanner;
            let found = s.tracked.get(s.detected).copied().flatten().filter(|_| message == SCAN_SUCCESSFUL);
            tell!(self, srv, Scp079FinishedScan { player, target: found.map(|t| Player(t.hub)) });
        }
    }

    /// One Scp079ScannerTrackedPlayer.Update per frame, round robin.
    fn refresh_tracked(&mut self, srv: &Server, id: u32) {
        let s = &self.computers[&id].scanner;
        let n = s.tracked.len();
        let Some((index, t)) = (1..=n)
            .map(|k| (s.last_refreshed + k) % n)
            .find_map(|i| s.tracked[i].map(|t| (i, t)))
        else {
            return;
        };
        let Some(pos) = srv.identity(t.hub).map(|p| p.position) else {
            return;
        };
        let faction = self.current_role(t.hub).map(|r| r.role.team().faction());
        let enemies = self
            .hub_ids()
            .into_iter()
            .filter(|&h| {
                self.current_role(h).is_some_and(|r| {
                    human_role(r.role) && Some(r.role.team().faction()) != faction
                }) && srv.identity(h).is_some_and(|p| {
                    (0..3).map(|i| (p.position[i] - pos[i]).powi(2)).sum::<f32>() < ENEMY_PROX_SQR
                })
            })
            .count();
        let zone = self.layout.room_zone(pos);
        let now = srv.local_time();
        let radius = AREA_BASELINE_RADIUS + AREA_ADDITIVE_RADIUS / enemies.max(1) as f32;
        let s = &mut self.computers.get_mut(&id).unwrap().scanner;
        s.last_refreshed = index;
        let t = s.tracked[index].as_mut().unwrap();
        let moved: f32 = (0..3).map(|i| (pos[i] - t.center[i]).powi(2)).sum();
        if let Some(zone) = zone {
            t.last_zone = zone;
        }
        if moved > radius * radius {
            t.reset_time = now;
            t.center = pos;
        }
        t.camping = now - t.reset_time > MAX_CAMPING_TIME;
    }

    /// Scp079ScannerSequence.UpdateSequence.
    fn update_scan(&mut self, srv: &Server, id: u32) -> u8 {
        let now = srv.local_time();
        let possible = self.scanning_possible(id);
        let pc = &self.computers[&id];
        let zones = pc.zones.iter().filter(|&&z| z).count();
        let (teams, zone_mask) = (pc.teams, pc.zones);
        loop {
            let s = &mut self.computers.get_mut(&id).unwrap().scanner;
            match s.step {
                Step::Init => {
                    if !possible {
                        return if std::mem::take(&mut s.was_enabled) { SCANNER_DISABLED } else { 0 };
                    }
                    s.next_scan = now + f64::from(COUNTDOWN);
                    s.countdown = COUNTDOWN;
                    s.prev_zones = zones;
                    s.was_enabled = true;
                    s.step = Step::CountingDown;
                    return SCAN_TIME_SYNC;
                }
                Step::CountingDown => {
                    if now >= s.next_scan {
                        s.teams = teams;
                        s.zones = zone_mask;
                        s.step = Step::FindNewTarget;
                        return 0;
                    }
                    if !possible {
                        s.step = Step::Init;
                        return 0;
                    }
                    let prev = std::mem::replace(&mut s.prev_zones, zones);
                    if zones <= prev {
                        return 0;
                    }
                    s.next_scan = (now + f64::from(s.countdown)).min(s.next_scan + ADD_ZONES_PENALTY);
                    return SCAN_TIME_SYNC;
                }
                Step::FindNewTarget => {
                    s.complete = now + SCANNING_TIME;
                    let (detect_teams, detect_zones) = (s.teams, s.zones);
                    let tracked = s.tracked.clone();
                    let candidates: Vec<usize> = tracked
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| t.map(|t| (i, t)))
                        .filter(|(_, t)| {
                            t.camping
                                && detect_zones.get(usize::from(t.last_zone)).copied().unwrap_or(false)
                                && self
                                    .current_role(t.hub)
                                    .and_then(|r| TEAM_FILTERS.iter().position(|&f| f == r.role.team()))
                                    .is_some_and(|f| detect_teams[f])
                        })
                        .map(|(i, _)| i)
                        .collect();
                    let s = &mut self.computers.get_mut(&id).unwrap().scanner;
                    if candidates.is_empty() {
                        s.step = Step::FailedCooldown;
                        return 0;
                    }
                    s.detected = candidates[crate::unity_random::stream().index(candidates.len())];
                    s.step = Step::UpdateTarget;
                    let hub = tracked[s.detected].unwrap().hub;
                    if self.get::<crate::state::PlayerEffectsController>(hub, 2).is_some() {
                        self.edit::<crate::state::PlayerEffectsController>(hub, 2, 1)
                            .timed_state(SCANNED, 1, SCANNED_DURATION);
                    }
                    return 0;
                }
                Step::FailedCooldown => {
                    if now < s.complete {
                        return 0;
                    }
                    s.step = Step::Init;
                    return SCAN_NO_RESULTS;
                }
                Step::UpdateTarget => {
                    if s.tracked[s.detected].is_some_and(|t| t.last_zone != ZONE_OTHER) {
                        if now < s.complete {
                            return 0;
                        }
                        s.step = Step::Init;
                        return SCAN_SUCCESSFUL;
                    }
                    s.step = Step::FindNewTarget;
                }
            }
        }
    }

    /// Scp079ScannerSequence.WriteRpc.
    fn send_tracker(&mut self, srv: &mut Server, id: u32) {
        let possible = self.scanning_possible(id);
        let s = &self.computers[&id].scanner;
        let message = s.message;
        let target = s.tracked.get(s.detected).copied().flatten();
        let position = target.and_then(|t| srv.identity(t.hub).map(|p| p.position));
        let (countdown, next) = (s.countdown, s.next_scan);
        let mut relative = NetworkWriter::new();
        if let Some(pos) = position {
            let coords = crate::layout::room_coords(pos);
            let center = [coords[0] as f32 * 15., pos[1], coords[2] as f32 * 15.];
            self.write_relative_position(&mut relative, center);
        }
        let player = target.and_then(|t| self.player_id(t.hub)).unwrap_or(0);
        self.server_send_rpc(srv, id, TRACKER, Recipients::Ready, |w| {
            use sl_mirror::WireWrite;
            w.write_u8(message);
            match message {
                SCAN_NO_RESULTS => w.write_u8(if possible { countdown as u8 } else { 0 }),
                SCAN_TIME_SYNC => w.write_f64(next),
                SCAN_SUCCESSFUL => {
                    crate::state::PlayerId(player).write_to(w).unwrap();
                    w.write_u8(countdown as u8);
                    w.write_bytes(relative.as_slice());
                }
                _ => {}
            }
        });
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

    #[tokio::test]
    async fn menus_relay_to_spectators_and_zones_slow_regeneration() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::Scp079);
        l.set_role(b, Role::Spectator);
        l.drain();
        let mut vars = Vec::new();
        for v in [1f32, 2., 3.] {
            vars.extend(v.to_le_bytes());
        }
        cmd(&mut l, a, MAP, vars.clone());
        assert!(l.outgoing(a, MESSAGE).is_empty());
        let mut expected = vec![13, 1];
        expected.extend(&vars);
        assert_eq!(l.outgoing(b, MESSAGE)[0][5..], expected[..]);
        cmd(&mut l, a, MAP, vec![]);
        assert!(l.outgoing(a, MESSAGE).is_empty());
        assert_eq!(l.outgoing(b, MESSAGE)[0][5..], [1, 0]);
        cmd(&mut l, a, SCANNER_MENU, vec![1]);
        assert_eq!(l.outgoing(a, MESSAGE)[0][5..], [1, 1]);
        assert!(l.world.computers[&a].scanner_open);
        cmd(&mut l, a, TEAMS, vec![0b0101]);
        assert_eq!(l.world.computers[&a].teams, [true, false, true, false]);
        cmd(&mut l, a, ZONES, vec![0b0110]);
        assert_eq!(l.outgoing(b, MESSAGE).last().unwrap()[5..], [1, 0b0110]);
        l.world.tick_computer(&mut l.server, a, 4.);
        // Tier 0 regenerates 2.5 aux/s, halved for each selected zone.
        assert_eq!(l.world.computers[&a].aux, 2.5);
    }

    #[tokio::test]
    async fn scanner_finds_campers_in_selected_zones() {
        let mut l = Lobby::new(2, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let [a, b] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::Scp079);
        l.set_role(b, Role::ClassD);
        let pc = l.world.computers.get_mut(&a).unwrap();
        assert!(pc.scanner.tracked.iter().flatten().any(|t| t.hub == b));
        pc.xp = 520;
        let zone = l.world.layout.room_zone(l.server.identity(b).unwrap().position).unwrap();
        l.world.computers.get_mut(&a).unwrap().zones[usize::from(zone)] = true;
        l.drain();
        l.world.tick_scanner(&mut l.server, a);
        let sync = l.outgoing(a, MESSAGE);
        assert_eq!(sync[0][6], SCAN_TIME_SYNC);
        let s = &mut l.world.computers.get_mut(&a).unwrap().scanner;
        assert_eq!(s.step, Step::CountingDown);
        // Fast-forward: the countdown ran out and the human camped too long.
        s.next_scan = 0.;
        for t in s.tracked.iter_mut().flatten() {
            t.reset_time = -100.;
        }
        l.world.tick_scanner(&mut l.server, a);
        l.world.tick_scanner(&mut l.server, a);
        let s = &l.world.computers[&a].scanner;
        assert_eq!(s.step, Step::UpdateTarget);
        assert_eq!(l.world.effect(b, SCANNED), 1);
        l.world.computers.get_mut(&a).unwrap().scanner.complete = 0.;
        l.drain();
        l.world.tick_scanner(&mut l.server, a);
        let msg = l.outgoing(a, MESSAGE);
        assert_eq!(msg[0][6], SCAN_SUCCESSFUL);
        assert_eq!(i32::from(msg[0][7]), l.world.player_id(b).unwrap());
        assert_eq!(msg[0][8], 20);
        // Leaving the human roles stops the tracking.
        l.set_role(b, Role::Spectator);
        assert!(l.world.computers[&a].scanner.tracked.iter().flatten().all(|t| t.hub != b));
        l.world.computers.get_mut(&a).unwrap().zones = [false; 6];
        l.drain();
        l.world.tick_scanner(&mut l.server, a);
        assert_eq!(l.outgoing(a, MESSAGE)[0][5..], [1, SCANNER_DISABLED]);
    }

    #[test]
    fn bool_arrays_pack_little_endian_bits() {
        let mut w = NetworkWriter::new();
        write_bools(&mut w, &[true, false, true, true]);
        assert_eq!(w.as_slice(), [0b1101]);
        let mut out = [false; 6];
        assert!(read_bools(&mut NetworkReader::new(&[0b100010]), &mut out));
        assert_eq!(out, [false, true, false, false, false, true]);
        assert!(!read_bools(&mut NetworkReader::new(&[]), &mut out));
    }
}
