//! SCP-079 camera state is per role. The shared map allocates sync IDs.
use crate::{roles::RoleTypeId as Role, subroutines::Recipients, World};
use sl_core::{ConnId, Server};
use sl_mirror::{NetworkReader, NetworkWriter};
use sl_plugin::api::{Camera, Player};

mod abilities;
mod blackout;
mod dummy;
mod rewards;
mod scanner;
pub(crate) use scanner::write_bools;

pub(crate) use rewards::Rewards;

const CURRENT: &str = "Scp079CurrentCameraSync";
const ROTATION: &str = "Scp079CameraRotationSync";
const AUX: &str = "Scp079AuxManager";
const INVALID_CAMERA: u8 = 9;
const NOT_ENOUGH_AUX: u8 = 6;
const SIGNAL_LOST: u8 = 36;

#[derive(Default)]
pub(crate) struct Computer {
    /// Scp079TierManager.TotalExp.
    xp: u32,
    marked: crate::HashMap<usize, f64>,
    next_tesla: f64,
    locked: Option<(usize, f64)>,
    cooldown: crate::subroutines::AbilityCooldown,
    lockdown: Vec<usize>,
    /// Scp079LockdownRoomAbility._lastLockedRoom.
    lockdown_room: usize,
    next_lockdown: f64,
    current: u16,
    axes: Option<[u8; 5]>,
    aux: f32,
    sent: u16,
    recovery: f64,
    speaking: bool,
    /// Scp079MapToggler.SyncState with Scp079MapGui.SyncVars.
    map: Option<[f32; 3]>,
    /// Scp079ScannerMenuToggler.SyncState.
    scanner_open: bool,
    /// Scp079ScannerTeamFilterSelector._selectedTeams.
    teams: [bool; 4],
    /// Scp079ScannerZoneSelector._selectedZones by FacilityZone.
    zones: [bool; 6],
    scanner: scanner::Sequence,
    /// Scp079BlackoutRoomAbility._blackoutCooldowns.
    blackouts: blackout::Cooldowns,
    /// Scp079BlackoutZoneAbility._cooldownTimer.
    zone_cooldown: crate::subroutines::AbilityCooldown,
    /// Scp079PingAbility._rateLimiter.
    pings: blackout::RateLimiter,
    /// Scp079LandlinePhoneAbility.CurPhone.
    phone: Option<usize>,
}

impl Computer {
    fn write_camera(&self, w: &mut NetworkWriter, error: u8) {
        w.write_u8(0);
        w.write_u16(self.current);
        w.write_u8(error);
    }
    pub(crate) fn lost(&self, now: f64) -> bool {
        self.recovery > now
    }
}

impl World {
    pub(crate) fn start_computer(&mut self, srv: &Server, id: u32) {
        let mut pc = Computer {
            current: self.layout.first_camera(self.warhead.detonated),
            teams: [true; 4],
            ..Default::default()
        };
        pc.scanner.tracked = vec![None; scanner::TRACKER_SIZE];
        let current = pc.current;
        self.computers.insert(id, pc);
        self.start_scanner(srv, id);
        self.camera_changed(current);
    }
    /// Scp079LandlinePhoneAbility.CurPhone of the player.
    pub(crate) fn computer_phone(&self, id: u32) -> Option<usize> {
        self.computers.get(&id)?.phone
    }
    /// Scp079CurrentCameraSync.SetCurrentCamera:
    /// SpawnablesDistributorBase.ServerSpawnForAllDoor for the room's doors.
    fn camera_changed(&mut self, camera: u16) {
        let Some(cam) = self.layout.camera(camera) else {
            return;
        };
        for i in 0..self.doors.len() {
            if self.doors.list[i].rooms.contains(&cam.room) {
                self.inventory.distributor.opened.push(i);
            }
        }
    }
    /// Scp079Role.IsInIdleRange: the current camera shares the gate's room coordinates.
    pub(crate) fn computer_idle_range(&self, id: u32, gate: [f32; 3]) -> bool {
        self.camera_position(id).is_some_and(|p| {
            crate::layout::room_coords(p) == crate::layout::room_coords(gate)
        })
    }
    /// Scp079Role.IsImmuneToWarhead: the last tier with another SCP outside
    /// the blast (on the surface and not inside an elevator).
    pub(crate) fn computer_warhead_immune(&self, srv: &Server, id: u32) -> bool {
        if self.computers.get(&id).is_none_or(|pc| pc.tier() < 4) {
            return false;
        }
        self.hub_ids().into_iter().any(|hub| {
            hub != id
                && self
                    .current_role(hub)
                    .is_some_and(|r| r.role.team() == crate::roles::Team::Scps)
                && srv.identity(hub).is_some_and(|p| {
                    self.layout.room_zone(p.position) == Some(4)
                        && !self.layout.inside_lift(p.position)
                })
        })
    }
    /// Scp079CurrentCameraSync.CurrentCamera.
    pub(crate) fn current_camera(&self, id: u32) -> Option<u16> {
        self.computers.get(&id).map(|c| c.current)
    }
    pub(crate) fn computer_camera(&self, id: u32) -> Option<crate::layout::cameras::Camera> {
        self.layout.camera(self.computers.get(&id)?.current)
    }
    pub(crate) fn camera_position(&self, id: u32) -> Option<[f32; 3]> {
        Some(
            self.layout
                .camera(self.computers.get(&id)?.current)?
                .position,
        )
    }
    pub(crate) fn sync_camera(&self, srv: &mut Server, id: u32, conn: ConnId) {
        let Some(pc) = self.computers.get(&id) else {
            return;
        };
        let to = Recipients::Conn(conn);
        self.server_send_rpc(srv, id, "Scp079TierManager", to, |w| w.write_u16(pc.xp as u16));
        self.sync_menus(srv, id, conn);
        self.server_send_rpc(srv, id, CURRENT, to, |w| pc.write_camera(w, 0));
        if let Some(axes) = pc.axes {
            self.server_send_rpc(srv, id, ROTATION, to, |w| {
                w.write_u16(pc.current);
                w.write_bytes(&axes)
            });
        }
        if pc.lost(srv.local_time()) {
            self.server_send_rpc(srv, id, "Scp079LostSignalHandler", to, |w| {
                w.write_f64(pc.recovery)
            });
        }
        if self.sessions.iter().any(|(&n, s)| {
            s.conn == conn
                && (n == id
                    || self
                        .current_role(n)
                        .is_some_and(|r| matches!(r.role, Role::Spectator | Role::Overwatch)))
        }) {
            self.server_send_rpc(srv, id, AUX, to, |w| w.write_u16(pc.aux as u16));
        }
    }
    pub(crate) fn computer_input(
        &mut self,
        srv: &mut Server,
        id: u32,
        class: &str,
        r: &mut NetworkReader<'_>,
    ) {
        let Some(pc) = self.computers.get_mut(&id) else {
            return;
        };
        if class == ROTATION {
            let (Ok(cam), Ok(axes)) = (r.read_u16(), r.read_bytes(5)) else {
                return;
            };
            if cam == 0 || cam != pc.current || pc.lost(srv.local_time()) || r.remaining() != 0 {
                return;
            }
            pc.axes = Some(axes.try_into().unwrap());
            self.server_send_rpc(srv, id, ROTATION, Recipients::Ready, |w| {
                w.write_u16(cam);
                w.write_bytes(axes)
            });
            return;
        }
        let (Ok(phase @ 0..=2), Ok(mut requested)) = (r.read_u8(), r.read_u16()) else {
            return;
        };
        if phase != 0 {
            // ClientSwitchTo announces the transition before the local animation.
            for (&other, s) in &self.sessions {
                if self
                    .current_role(other)
                    .is_some_and(|r| matches!(r.role, Role::Spectator | Role::Overwatch))
                {
                    self.server_send_rpc(srv, id, CURRENT, Recipients::Conn(s.conn), |w| {
                        w.write_u8(phase);
                        w.write_u16(requested)
                    });
                }
            }
            return;
        }
        let before = pc.current;
        let error = match (
            self.layout.camera(pc.current),
            self.layout.camera(requested),
        ) {
            (Some(from), Some(to)) => {
                let cost = from.cost(to);
                if cost > pc.aux {
                    NOT_ENOUGH_AUX
                } else if pc.lost(srv.local_time()) || (self.warhead.detonated && to.zone != 4) {
                    SIGNAL_LOST
                } else if requested == before {
                    pc.aux -= cost;
                    0
                } else if let Some(asked) =
                    ask!(self, srv, Scp079ChangingCamera { player: Player(id), camera: Camera(requested.into()) })
                {
                    if let Some(camera) = u16::try_from(asked.camera.0).ok().filter(|&c| self.layout.camera(c).is_some()) {
                        requested = camera;
                    }
                    let pc = self.computers.get_mut(&id).unwrap();
                    pc.aux -= cost;
                    if requested != before {
                        pc.current = requested;
                        pc.axes = None;
                    }
                    0
                } else {
                    SIGNAL_LOST
                }
            }
            _ => INVALID_CAMERA,
        };
        let changed = self.computers[&id].current != before;
        if changed {
            self.camera_changed(requested);
            self.revalidate_phone(srv, id);
        }
        let pc = &self.computers[&id];
        self.server_send_rpc(srv, id, CURRENT, Recipients::Ready, |w| {
            pc.write_camera(w, error)
        });
        if changed {
            tell!(self, srv, Scp079ChangedCamera { player: Player(id), camera: Camera(requested.into()) });
        }
    }

    /// Switches the camera without asking or paying.
    pub(crate) fn set_computer_camera(&mut self, srv: &mut Server, id: u32, camera: u16) {
        let Some(pc) = self.computers.get_mut(&id).filter(|pc| pc.current != camera) else {
            return;
        };
        if self.layout.camera(camera).is_none() {
            return;
        }
        pc.current = camera;
        pc.axes = None;
        self.camera_changed(camera);
        self.revalidate_phone(srv, id);
        let pc = &self.computers[&id];
        self.server_send_rpc(srv, id, CURRENT, Recipients::Ready, |w| pc.write_camera(w, 0));
    }
    /// TotalExp and the level, from 1.
    pub(crate) fn computer_progress(&self, id: u32) -> Option<(u32, u32)> {
        self.computers.get(&id).map(|pc| (pc.xp, pc.tier() as u32 + 1))
    }
    /// CurrentAux and MaxAux.
    pub(crate) fn computer_energy(&self, id: u32) -> Option<(f32, f32)> {
        self.computers.get(&id).map(|pc| (pc.aux, pc.max_aux()))
    }
    pub(crate) fn set_computer_energy(&mut self, id: u32, energy: f32) {
        if let Some(pc) = self.computers.get_mut(&id) {
            pc.aux = energy.clamp(0., pc.max_aux());
        }
    }
    pub(crate) fn computer_lost(&self, id: u32, now: f64) -> bool {
        self.computers.get(&id).is_none_or(|pc| pc.lost(now))
    }

    /// ServerProcessCmd of the menu, scanner, blackout, ping and landline subroutines.
    pub(crate) fn computer_menu(&mut self, srv: &mut Server, id: u32, class: &str, r: &mut NetworkReader<'_>) {
        if !self.computers.contains_key(&id) {
            return;
        }
        match class {
            scanner::MAP | scanner::SCANNER_MENU | scanner::TEAMS | scanner::ZONES => {
                self.scanner_input(srv, id, class, r)
            }
            _ => self.blackout_input(srv, id, class, r),
        }
    }

    pub(crate) fn tick_computer(&mut self, srv: &mut Server, id: u32, dt: f32) {
        let Some(pc) = self.computers.get_mut(&id) else {
            return;
        };
        let now = srv.local_time();
        if self.warhead.detonated && self.layout.camera(pc.current).is_some_and(|c| c.zone != 4) {
            pc.current = self.layout.first_camera(true);
            pc.axes = None;
            pc.recovery = now + 3.;
            let current = pc.current;
            self.camera_changed(current);
            self.revalidate_phone(srv, id);
            let pc = &self.computers[&id];
            self.server_send_rpc(srv, id, "Scp079LostSignalHandler", Recipients::Ready, |w| {
                w.write_f64(pc.recovery)
            });
            self.server_send_rpc(srv, id, CURRENT, Recipients::Ready, |w| {
                pc.write_camera(w, 0)
            });
            tell!(self, srv, Scp079ChangedCamera { player: Player(id), camera: Camera(current.into()) });
        }
        self.tick_devices(srv, id, dt);
        self.tick_scanner(srv, id);
        let pc = self.computers.get_mut(&id).unwrap();
        pc.aux = if pc.lost(now) {
            0.
        } else {
            let rate = if pc.locked.is_some() || !pc.lockdown.is_empty() {
                0.
            } else {
                // Scp079ScannerZoneSelector.AuxRegenMultiplier.
                let zones = pc.zones.iter().filter(|&&z| z).count();
                [2.5, 3., 3.5, 4., 5.][pc.tier()] / (1 << zones) as f32
            };
            (pc.aux + dt * rate).min(pc.max_aux())
        };
        let aux = pc.aux as u16;
        let changed = pc.sent != aux;
        pc.sent = aux;
        let speaking = self
            .sessions
            .get(&id)
            .is_some_and(|s| s.voice.speaking(now, 1))
            && !pc.lost(now);
        if std::mem::replace(&mut pc.speaking, speaking) != speaking {
            self.server_send_rpc(srv, id, "Scp079SpeakerAbility", Recipients::Ready, |w| {
                w.write_bool(speaking)
            });
        }
        if changed {
            for (&n, s) in &self.sessions {
                if n == id || self.deaths.spectating.get(&n) == Some(&id) {
                    self.server_send_rpc(srv, id, AUX, Recipients::Conn(s.conn), |w| {
                        w.write_u16(aux)
                    });
                }
            }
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
    fn cmd(l: &mut Lobby, index: u8, payload: Vec<u8>) {
        l.world.process_subroutine(
            &mut l.server,
            l.players[0],
            Received {
                index,
                target: 0,
                role: Role::Scp079 as i8,
                payload,
            },
        );
    }
    #[tokio::test]
    async fn plugins_forbid_locks_and_lockdowns() {
        use crate::{layout::doors::lock, plugins::tests::Spy};
        use sl_plugin::{api::{Door, Player, Room}, events::*};
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        l.set_role(a, Role::Scp079);
        let spy = Spy::new(&mut l);
        // A camera that sees doors of its room that both abilities may use.
        let usable = |l: &Lobby, room: usize| {
            let doors = &l.world.doors.list;
            doors.iter().position(|d| {
                d.rooms.contains(&room) && d.kind != crate::layout::doors::Kind::Checkpoint && d.vars.locks == 0 && !d.ignore_lockdowns()
            })
        };
        let (cam, room, door) = (1..1000)
            .find_map(|n| {
                let c = l.world.layout.camera(n).filter(|c| c.zone != 4)?;
                Some((n, c.room, usable(&l, c.room)?))
            })
            .unwrap();
        let pc = l.world.computers.get_mut(&a).unwrap();
        (pc.xp, pc.current) = (2000, cam);
        let press = |l: &mut Lobby, class: &str| {
            let net = l.world.doors.list[door].primary().0.to_le_bytes();
            let pc = l.world.computers.get_mut(&a).unwrap();
            (pc.aux, pc.cooldown) = (200., Default::default());
            l.world.computer_device(&mut l.server, a, class, &mut NetworkReader::new(&net));
            let locks = l.world.doors.list[door].vars.locks;
            (locks & lock::REGULAR_079 != 0, l.world.computers[&a].aux)
        };
        let (player, handle) = (Player(a), Door(door as u32));
        spy.on(|e: &mut Scp079LockingDoor| e.cancel());
        assert_eq!(press(&mut l, "Scp079DoorLockChanger"), (false, 200.));
        assert!(spy.took::<Scp079LockedDoor>().is_empty());
        spy.on(|_: &mut Scp079LockingDoor| {});
        assert!(press(&mut l, "Scp079DoorLockChanger").0);
        let e = spy.took::<Scp079LockedDoor>();
        assert_eq!((e.len(), e[0].player, e[0].door), (1, player, handle));
        spy.on(|e: &mut Scp079UnlockingDoor| e.cancel());
        assert!(press(&mut l, "Scp079DoorLockReleaser").0 && press(&mut l, "Scp079DoorLockChanger").0);
        assert!(spy.took::<Scp079UnlockedDoor>().is_empty());
        spy.on(|_: &mut Scp079UnlockingDoor| {});
        assert!(!press(&mut l, "Scp079DoorLockReleaser").0);
        assert_eq!(spy.took::<Scp079UnlockedDoor>()[0].door, handle);

        spy.on(|e: &mut Scp079LockingRoom| e.cancel());
        press(&mut l, "Scp079LockdownRoomAbility");
        assert!(l.world.computers[&a].lockdown.is_empty() && spy.took::<Scp079LockedRoom>().is_empty());
        spy.on(|_: &mut Scp079LockingRoom| {});
        assert_eq!(press(&mut l, "Scp079LockdownRoomAbility").1, 80.);
        assert_eq!(spy.took::<Scp079LockedRoom>()[0].room, Room(room as u32));
        l.world.computers.get_mut(&a).unwrap().next_lockdown -= 7.;
        l.world.tick_devices(&mut l.server, a, 0.02);
        let e = spy.took::<Scp079UnlockedRoom>();
        assert_eq!((e.len(), e[0].player, e[0].room), (1, player, Room(room as u32)));
    }
    #[tokio::test]
    async fn devices_use_current_room_and_lose_signal_on_shatter() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        l.set_role(a, Role::Scp079);
        let gate = l.world.teslas.gates[0].position;
        let cam = (1..1000)
            .find(|&n| {
                l.world.layout.camera(n).is_some_and(|c| {
                    crate::layout::room_coords(c.position) == crate::layout::room_coords(gate)
                })
            })
            .unwrap();
        let pc = l.world.computers.get_mut(&a).unwrap();
        pc.current = cam;
        pc.aux = 100.;
        pc.next_tesla = -1.;
        cmd(&mut l, 27, vec![]);
        assert_eq!(l.world.computers[&a].aux, 60.);
        cmd(&mut l, 27, vec![]);
        assert_eq!(l.world.computers[&a].aux, 60.);
        let room = l.world.layout.camera(cam).unwrap().room;
        l.world.shatter_camera(&mut l.server, room);
        assert!(l.world.computers[&a].lost(l.server.local_time()));
        l.world.tick_computer(&mut l.server, a, 0.1);
        assert_eq!(l.world.computers[&a].aux, 0.);
        assert!(l.world.intercom.component.is_some());
    }
    #[tokio::test]
    async fn switch_and_rotate() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else {
            unreachable!()
        };
        l.set_role(a, Role::Scp079);
        l.set_role(b, Role::Spectator);
        let start = l.world.computers[&a].current;
        let cam = l.world.layout.camera(start).unwrap();
        assert_eq!(cam.zone, 2);
        let dest = l.world.layout.first_camera(true);
        let cost = cam.cost(l.world.layout.camera(dest).unwrap());
        assert_eq!(cost, 35.);
        let [lo, hi] = dest.to_le_bytes();
        l.drain();
        cmd(&mut l, 6, vec![2, lo, hi]);
        assert!(l.outgoing(a, MESSAGE).is_empty());
        assert_eq!(&l.outgoing(b, MESSAGE)[0][5..], &[3, 2, lo, hi]);
        cmd(&mut l, 6, vec![0, lo, hi]);
        let [x, y] = start.to_le_bytes();
        assert_eq!(
            &l.outgoing(a, MESSAGE)[0][5..],
            &[4, 0, x, y, NOT_ENOUGH_AUX]
        );
        l.world.tick_computer(&mut l.server, a, 40.);
        l.drain();
        cmd(&mut l, 6, vec![0, lo, hi]);
        assert_eq!(&l.outgoing(a, MESSAGE)[0][5..], &[4, 0, lo, hi, 0]);
        assert_eq!(l.world.computers[&a].aux, 100. - cost);
        cmd(&mut l, 5, vec![x, y, 1, 2, 3, 4, 5]);
        assert!(l.outgoing(a, MESSAGE).is_empty());
        cmd(&mut l, 5, vec![lo, hi, 1, 2, 3, 4, 5]);
        assert_eq!(&l.outgoing(a, MESSAGE)[0][5..], &[7, lo, hi, 1, 2, 3, 4, 5]);
        cmd(&mut l, 6, vec![0, 0, 0]);
        assert_eq!(
            &l.outgoing(a, MESSAGE)[0][5..],
            &[4, 0, lo, hi, INVALID_CAMERA]
        );
    }
}
