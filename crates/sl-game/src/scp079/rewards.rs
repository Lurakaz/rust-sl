//! Scp079RewardManager with Scp079TierManager.ServerGrantExperience, and the
//! static reward listeners: TerminationRewards, HumanBlockingRewards and
//! TeammateProtectionRewards.
use crate::HashMap;
use super::{Recipients, Role, Server, World};
use crate::{
    damage::{DamageHandler, Kind},
    layout::doors::lock,
    roles::Team,
};
use sl_plugin::api::Player;

const TIER: &str = "Scp079TierManager";
/// Scp079TierManager.AbsoluteThresholds: `_levelupThresholds` [100, 170, 250, 500] accumulated.
pub(super) const ABSOLUTE_THRESHOLDS: [u32; 4] = [100, 270, 520, 1020];
/// Scp079RewardManager.MarkDuration.
const MARK_DURATION: f64 = 12.;

/// Scp079HudTranslation experience reasons.
pub(crate) mod reason {
    pub const ADMIN_COMMAND: u8 = 45;
    pub const TERMINATION_ASSIST: u8 = 46;
    pub const TERMINATION_DIRECT: u8 = 47;
    pub const TERMINATION_WITNESS: u8 = 48;
    pub const BLOCKING_HUMAN: u8 = 49;
    pub const TEAMMATE_PROTECTION: u8 = 50;
    pub const HID_STOPPED: u8 = 51;
}

/// HumanBlockingRewards constants.
const BLOCK_MIN_DOT: f32 = 0.5;
const BLOCK_COOLDOWN: f64 = 5.;
const BLOCK_REWARD: u16 = 5;
const BLOCK_SQR_DISTANCE: f32 = 400.;
/// TeammateProtectionRewards constants.
const PROTECTION_COOLDOWN: f64 = 10.;
const PROTECTION_REWARDS: [u16; 6] = [0, 10, 15, 25, 40, 60];
const PROTECTION_MIN_DAMAGE: f32 = 100.;
const PROTECTION_TIME_TOLERANCE: f64 = 6.;
const PROTECTION_ATTACKERS_LIMIT: usize = 5;

/// HidStoppedReward constants.
const HID_REWARD: u16 = 50;
const HID_MIN_READINESS: f32 = 0.75;
const HID_DAMAGE_COOLDOWN: f64 = 10.;
const HID_SCP_PROXIMITY_SQR: f32 = 600.;

/// TeammateProtectionRewards.TrackedTeammate.
#[derive(Default)]
struct Teammate {
    last_damage: f64,
    received: f32,
    /// `_attackers` in Dictionary insertion order: attacker net id and expiry.
    attackers: Vec<(u32, f64)>,
}

/// The static state shared by every SCP-079 instance.
#[derive(Default)]
pub(crate) struct Rewards {
    /// HumanBlockingRewards._lastBlockTime.
    last_block: f64,
    /// TeammateProtectionRewards._grantTargetCooldown.
    protection_cooldown: f64,
    /// TeammateProtectionRewards.Teammates by hub.
    teammates: HashMap<u32, Teammate>,
    /// HidStoppedReward._available and _microDamageCooldown.
    hid_available: bool,
    hid_cooldown: f64,
}

fn flat_normalized(mut v: [f32; 3]) -> [f32; 3] {
    v[1] = 0.;
    normalized(v)
}
fn normalized(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    // Vector3.normalized returns zero below kEpsilon.
    if len > 1e-5 {
        v.map(|x| x / len)
    } else {
        [0.; 3]
    }
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

/// TerminationRewards.TryGetBaseReward.
fn base_reward(role: Role) -> Option<u16> {
    Some(match role.team() {
        Team::ChaosInsurgency | Team::OtherAlive => 50,
        Team::ClassD => 30,
        Team::Scientists => 40,
        Team::FoundationForces if role == Role::FacilityGuard => 30,
        Team::FoundationForces => 50,
        Team::Flamingos => 15,
        _ => return None,
    })
}

/// TeammateProtectionRewards.ValidateRole: an FpcStandardRoleBase on the SCP team.
fn protected_role(role: Role) -> bool {
    role.team() == Team::Scps && role != Role::Scp079
}

impl World {
    /// AddExperienceCommand, SetExperienceCommand and SetLevelCommand for one
    /// player; false when the player isn't SCP-079.
    pub(crate) fn experience_command(&mut self, srv: &mut Server, id: u32, command: &str, value: i32) -> bool {
        if !self.computers.contains_key(&id) {
            return false;
        }
        let total = match command {
            "addexperience" => {
                let amount = value.clamp(0, i32::from(u16::MAX)) as u16;
                self.grant_exp(srv, id, amount, reason::ADMIN_COMMAND, Role::None);
                return true;
            }
            // SetLevelCommand decrements the level twice before indexing AbsoluteThresholds.
            "setlevel" if value <= 1 => 0,
            "setlevel" => ABSOLUTE_THRESHOLDS[(value - 2).clamp(0, 3) as usize],
            _ => value.max(0) as u32,
        };
        self.set_exp(srv, id, total, |world, srv, total| {
            world.server_send_rpc(srv, id, TIER, Recipients::Ready, |w| w.write_u16(total));
        });
        true
    }

    /// Scp079TierManager.TotalExp and AccessTier. A level plugins refuse stays just out of reach.
    /// `send` gets the new total, which is an int written as a ushort.
    fn set_exp(&mut self, srv: &mut Server, id: u32, mut total: u32, send: impl FnOnce(&Self, &mut Server, u16)) {
        let level = |xp: u32| ABSOLUTE_THRESHOLDS.partition_point(|&n| n <= xp);
        let player = Player(id);
        let pc = &self.computers[&id];
        let (old, tier) = (pc.tier(), level(total) as u32 + 1);
        if level(total) > old && !allowed!(self, srv, Scp079LevelingUp { player, tier }) {
            total = ABSOLUTE_THRESHOLDS[old] - 1;
        }
        self.computers.get_mut(&id).unwrap().xp = total;
        send(self, srv, total as u16);
        if level(total) > old {
            tell!(self, srv, Scp079LeveledUp { player, tier });
        }
    }

    /// Scp079RewardManager.MarkRoom.
    pub(super) fn mark_room(&mut self, id: u32, room: usize, now: f64) {
        if let Some(pc) = self.computers.get_mut(&id) {
            pc.marked.insert(room, now);
        }
    }

    /// Scp079RewardManager.CheckForRoomInteractions(Scp079Role, RoomIdentifier).
    pub(super) fn room_marked(&self, id: u32, room: usize, now: f64) -> bool {
        self.computers
            .get(&id)
            .and_then(|pc| pc.marked.get(&room))
            .is_some_and(|&start| now - start <= MARK_DURATION)
    }

    /// Scp079RewardManager.CheckForRoomInteractions(Vector3) over every instance.
    pub(crate) fn room_interactions(&self, position: [f32; 3], now: f64) -> bool {
        self.layout.room_at(position).is_some_and(|room| {
            self.computers
                .keys()
                .any(|&id| self.room_marked(id, room, now))
        })
    }

    /// Scp079RewardManager.GrantExp through Scp079TierManager.ServerGrantExperience.
    /// The queued notification and the new total go to everyone (ServerSendRpc(toAll)).
    pub(crate) fn grant_exp(&mut self, srv: &mut Server, id: u32, amount: u16, reason: u8, subject: Role) {
        if amount == 0 || !self.computers.contains_key(&id) {
            return;
        }
        let player = Player(id);
        let Some(asked) = ask!(self, srv, Scp079GainingExperience { player, amount: amount.into() }) else {
            return;
        };
        let amount = u16::try_from(asked.amount).unwrap_or(u16::MAX);
        let total = self.computers[&id].xp.saturating_add(amount.into());
        self.set_exp(srv, id, total, |world, srv, total| {
            world.server_send_rpc(srv, id, TIER, Recipients::Ready, |w| {
                w.write_u16(total);
                w.write_u16(amount);
                w.write_u8(reason);
                w.write_i8(subject as i8)
            });
        });
        tell!(self, srv, Scp079GainedExperience { player, amount: amount.into() });
    }

    /// TerminationRewards.OnHumanTerminated for every active instance.
    pub(crate) fn computer_reward(&mut self, srv: &mut Server, id: u32, handler: &DamageHandler) {
        if self.computers.is_empty() || !self.movement.active(id) {
            return;
        }
        let role = self.current_role(id).unwrap().role;
        let Some(base) = base_reward(role) else {
            return;
        };
        // EvaluateGainReason: a non-SCP attacker other than the victim is Zoom.
        if handler.kind.has_attacker()
            && handler.attacker.role.team() != Team::Scps
            && handler.attacker.hub != Some(id)
        {
            return;
        }
        let Some(room) = srv
            .identity(id)
            .and_then(|p| self.layout.room_at(p.position))
        else {
            return;
        };
        let now = srv.local_time();
        let mut owners: Vec<u32> = self.computers.keys().copied().collect();
        owners.sort_unstable();
        for owner in owners {
            let marked = self.room_marked(owner, room, now);
            let (reward, reason) = if matches!(handler.kind, Kind::Tesla { .. }) {
                if !marked {
                    continue;
                }
                (2 * base, reason::TERMINATION_DIRECT)
            } else if marked {
                (base, reason::TERMINATION_ASSIST)
            } else if self
                .layout
                .camera(self.computers[&owner].current)
                .is_some_and(|c| c.room == room)
            {
                (base / 2, reason::TERMINATION_WITNESS)
            } else {
                continue;
            };
            self.grant_exp(srv, owner, reward, reason, role);
        }
    }

    /// HidStoppedReward on OnAnyPlayerDied.
    pub(crate) fn hid_holder_died(&mut self, srv: &mut Server, id: u32) {
        let serial = self.held_serial(id);
        if self.rewards079.hid_available && serial != 0 && self.micro_windup(serial) >= HID_MIN_READINESS {
            self.grant_hid_stopped(srv, id);
        }
    }

    /// HidStoppedReward on CycleController.OnPhaseChanged(WindingDown).
    pub(crate) fn hid_winding_down(&mut self, srv: &mut Server, serial: u16) {
        if !self.rewards079.hid_available
            || srv.local_time() < self.rewards079.hid_cooldown
            || self.micro_windup(serial) < HID_MIN_READINESS
        {
            return;
        }
        if let Some(holder) = self.hub_ids().into_iter().find(|&id| self.held_serial(id) == serial) {
            self.grant_hid_stopped(srv, holder);
        }
    }

    /// HidStoppedReward.TryGrant.
    fn grant_hid_stopped(&mut self, srv: &mut Server, holder: u32) {
        let at = |id: u32| srv.identity(id).filter(|_| self.movement.active(id)).map(|p| p.position);
        let Some(position) = at(holder) else {
            return;
        };
        let Some(room) = self.layout.room_at(position) else {
            return;
        };
        let nearby = self.hub_ids().into_iter().any(|id| {
            self.current_role(id)
                .is_some_and(|r| r.role.team() == Team::Scps && r.role != Role::Scp0492)
                && at(id).map(|p| sub(p, position)).is_some_and(|d| dot(d, d) < HID_SCP_PROXIMITY_SQR)
        });
        if !nearby {
            return;
        }
        let now = srv.local_time();
        let mut owners: Vec<u32> = self.computers.keys().copied().collect();
        owners.sort_unstable();
        for owner in owners {
            if self.room_marked(owner, room, now) {
                self.rewards079.hid_available = false;
                self.grant_exp(srv, owner, HID_REWARD, reason::HID_STOPPED, Role::None);
            }
        }
    }

    /// TeammateProtectionRewards OnRoleChanged and ReferenceHub.OnPlayerRemoved,
    /// and HidStoppedReward's role subscriber.
    pub(crate) fn protection_role_changed(&mut self, id: u32, prev: Role, cur: Role) {
        self.rewards079.hid_available |= cur == Role::Scp079;
        if protected_role(prev) {
            self.rewards079.teammates.remove(&id);
        }
        if protected_role(cur) {
            self.rewards079.teammates.insert(id, Teammate::default());
        }
    }

    /// ReferenceHub.OnPlayerRemoved: TeammateProtectionRewards and Scp079ScannerTracker.
    pub(crate) fn computer_player_removed(&mut self, id: u32) {
        self.rewards079.teammates.remove(&id);
        self.scanner_untrack(id);
    }

    /// TrackedTeammate.OnDamaged and HidStoppedReward on OnAnyPlayerDamaged.
    pub(crate) fn protection_damaged(&mut self, srv: &Server, id: u32, h: &DamageHandler) {
        if self.rewards079.hid_available && matches!(h.kind, Kind::MicroHid { .. }) {
            self.rewards079.hid_cooldown = srv.local_time() + HID_DAMAGE_COOLDOWN;
        }
        if !h.kind.has_attacker() || matches!(h.kind, Kind::Scp018 { .. } | Kind::Explosion { .. }) {
            return;
        }
        let Some(t) = self.rewards079.teammates.get_mut(&id) else {
            return;
        };
        let now = srv.local_time();
        if now > t.last_damage {
            t.received = 0.;
        }
        t.received += h.dealt_health;
        t.last_damage = now + PROTECTION_TIME_TOLERANCE;
        let attacker = h.attacker.hub.unwrap_or(h.attacker.net_id);
        match t.attackers.iter_mut().find(|(n, _)| *n == attacker) {
            Some(entry) => entry.1 = t.last_damage,
            None => t.attackers.push((attacker, t.last_damage)),
        }
    }

    /// Scp079DoorAbility.OnServerAnyDoorInteraction: HumanBlockingRewards and
    /// TeammateProtectionRewards for a door the ability left closed.
    pub(super) fn door_interaction(&mut self, srv: &mut Server, id: u32, door: usize) {
        let d = &self.doors.list[door];
        if d.vars.target {
            return;
        }
        let (position, forward, rooms, locks) = (
            <[f32; 3]>::from(d.position.coords),
            <[f32; 3]>::from(d.forward),
            d.rooms.clone(),
            d.vars.locks,
        );
        self.human_blocking(srv, id, position, &rooms);
        self.teammate_protection(srv, id, position, forward, locks);
    }

    /// HumanBlockingRewards.ProcessBlockage.
    pub(super) fn human_blocking(&mut self, srv: &mut Server, id: u32, door: [f32; 3], rooms: &[usize]) {
        let now = srv.local_time();
        if self.rewards079.last_block + BLOCK_COOLDOWN > now {
            return;
        }
        if rooms.iter().any(|&room| self.blocking_room(srv, room, door)) {
            self.grant_exp(srv, id, BLOCK_REWARD, reason::BLOCKING_HUMAN, Role::None);
            self.rewards079.last_block = now;
        }
    }

    /// HumanBlockingRewards.CheckRoom. FpcMotor.MoveDirection is the last
    /// tick's velocity on the server.
    fn blocking_room(&self, srv: &Server, room: usize, door: [f32; 3]) -> bool {
        let mut scps = Vec::new();
        let mut humans = Vec::new();
        for hub in self.hub_ids() {
            let Some(pos) = srv.identity(hub).map(|p| p.position) else {
                continue;
            };
            if !self.movement.active(hub) || self.layout.room_at(pos) != Some(room) {
                continue;
            }
            if self.current_role(hub).is_some_and(|r| r.role.team() == Team::Scps) {
                scps.push((pos, self.motor_velocity(hub)));
            } else {
                humans.push(pos);
            }
        }
        scps.iter().any(|&(scp, velocity)| {
            let forward = flat_normalized(normalized(velocity));
            dot(forward, flat_normalized(sub(door, scp))) >= BLOCK_MIN_DOT
                && humans.iter().any(|&human| {
                    let d = sub(human, scp);
                    dot(d, d) <= BLOCK_SQR_DISTANCE
                        && dot(forward, flat_normalized(d)) >= BLOCK_MIN_DOT
                })
        })
    }

    /// TeammateProtectionRewards.CheckBlock: attackers left on the other side
    /// of the door's local Z plane from the teammate they hurt.
    fn teammate_protection(&mut self, srv: &mut Server, id: u32, door: [f32; 3], forward: [f32; 3], locks: u16) {
        let now = srv.local_time();
        if locks & (lock::LOCKDOWN_079 | lock::REGULAR_079) == 0
            || self.rewards079.protection_cooldown > now
        {
            return;
        }
        let side = |p: [f32; 3]| dot(sub(p, door), forward) > 0.;
        let mut crossings = 0;
        let mut hubs: Vec<u32> = self.rewards079.teammates.keys().copied().collect();
        hubs.sort_unstable();
        for hub in hubs {
            let t = &self.rewards079.teammates[&hub];
            if now > t.last_damage || t.received < PROTECTION_MIN_DAMAGE {
                continue;
            }
            let attackers: Vec<[f32; 3]> = t
                .attackers
                .iter()
                .filter(|&&(_, at)| at <= t.last_damage)
                .filter(|&&(n, _)| self.movement.active(n))
                .filter_map(|&(n, _)| srv.identity(n).map(|p| p.position))
                .take(PROTECTION_ATTACKERS_LIMIT)
                .collect();
            let t = self.rewards079.teammates.get_mut(&hub).unwrap();
            t.attackers.clear();
            t.received = 0.;
            let Some(teammate) = srv.identity(hub).map(|p| p.position) else {
                continue;
            };
            crossings += attackers.iter().filter(|&&a| side(a) != side(teammate)).count();
        }
        let reward = PROTECTION_REWARDS[crossings.min(PROTECTION_REWARDS.len() - 1)];
        self.grant_exp(srv, id, reward, reason::TEAMMATE_PROTECTION, Role::None);
        self.rewards079.protection_cooldown = now + PROTECTION_COOLDOWN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{damage::Footprint, test_support::Lobby};

    #[tokio::test]
    async fn terminations_in_marked_and_watched_rooms() {
        let mut l = Lobby::new(2, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let [pc, victim] = l.players[..] else { unreachable!() };
        l.set_role(pc, Role::Scp079);
        l.set_role(victim, Role::Scientist);
        let cam = l.world.computers[&pc].current;
        let camera = l.world.layout.camera(cam).unwrap();
        l.server.identity_mut(victim).unwrap().position = camera.position;
        let room = l.world.layout.room_at(camera.position).unwrap();
        assert_eq!(room, camera.room);
        let universal = DamageHandler::universal(-1., crate::damage::translations::POCKET_DECAY);
        // Witness: the room is on camera but not marked.
        l.world.computer_reward(&mut l.server, victim, &universal);
        assert_eq!(l.world.computers[&pc].xp, 20);
        let now = l.server.local_time();
        l.world.mark_room(pc, room, now);
        l.world.computer_reward(&mut l.server, victim, &universal);
        assert_eq!(l.world.computers[&pc].xp, 60);
        // Direct: a tesla kill in a marked room pays double.
        let tesla = DamageHandler::new(Kind::Tesla { reason: 0 }, -1., Footprint::default());
        l.world.computer_reward(&mut l.server, victim, &tesla);
        assert_eq!(l.world.computers[&pc].xp, 140);
        assert!(l.world.room_interactions(camera.position, now));
        // A human attacker is Zoom and pays nothing.
        let mut shot = DamageHandler::new(Kind::Scp1507, -1., l.world.footprint(victim));
        shot.attacker.hub = Some(victim + 100);
        l.world.computer_reward(&mut l.server, victim, &shot);
        assert_eq!(l.world.computers[&pc].xp, 140);
        assert_eq!(l.world.computers[&pc].tier(), 1);
    }

    #[tokio::test]
    async fn stopping_a_wound_up_micro_near_an_scp_pays_once() {
        let mut l = Lobby::new(3, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let [pc, human, scp] = l.players[..] else { unreachable!() };
        l.set_role(pc, Role::Scp079);
        l.set_role(human, Role::NtfCaptain);
        l.set_role(scp, Role::Scp0492);
        let at = l.world.layout.camera(l.world.computers[&pc].current).unwrap();
        for id in [human, scp] {
            l.server.identity_mut(id).unwrap().position = at.position;
        }
        let kind = crate::inventory::ItemType::MicroHID;
        l.world.server_drop_everything(&mut l.server, human);
        let serial = l.world.server_add_item(&mut l.server, human, kind).unwrap();
        l.world.server_select_item(&mut l.server, human, serial);
        l.world.mark_room(pc, at.room, 0.);
        let xp = |l: &Lobby| l.world.computers[&pc].xp;
        l.world.set_micro_windup(serial, 0.7);
        l.world.hid_holder_died(&mut l.server, human);
        l.world.set_micro_windup(serial, 0.8);
        // Zombies do not count as teammates.
        l.world.hid_holder_died(&mut l.server, human);
        assert_eq!(xp(&l), 0);
        l.set_role(scp, Role::Scp173);
        l.server.identity_mut(scp).unwrap().position = at.position;
        // Recent damage only blocks the wind-down.
        let hit = DamageHandler::new(Kind::MicroHid { mode: 0, prevent_ragdoll: false }, 1., Footprint::default());
        l.world.protection_damaged(&l.server, scp, &hit);
        l.world.hid_winding_down(&mut l.server, serial);
        assert_eq!(xp(&l), 0);
        l.world.hid_holder_died(&mut l.server, human);
        l.world.hid_holder_died(&mut l.server, human);
        assert_eq!(xp(&l), 50);
    }

    #[tokio::test]
    async fn experience_commands_and_warhead_immunity() {
        let mut l = Lobby::new(2, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let [pc, scp] = l.players[..] else { unreachable!() };
        l.set_role(pc, Role::Scp079);
        l.set_role(scp, Role::Scp173);
        let (w, srv) = (&mut l.world, &mut l.server);
        assert!(!w.experience_command(srv, scp, "setlevel", 5));
        for (level, total) in [(1, 0), (2, 100), (5, 1020), (9, 1020)] {
            assert!(w.experience_command(srv, pc, "setlevel", level));
            assert_eq!(w.computers[&pc].xp, total);
        }
        w.experience_command(srv, pc, "setexperience", 90);
        w.experience_command(srv, pc, "addexperience", 11);
        assert_eq!((w.computers[&pc].xp, w.computers[&pc].tier()), (101, 1));
        // The last tier survives the warhead while an SCP is on the surface.
        let surface = w.layout.camera(w.layout.first_camera(true)).unwrap().position;
        srv.identity_mut(scp).unwrap().position = surface;
        assert!(!w.computer_warhead_immune(srv, pc));
        w.experience_command(srv, pc, "setlevel", 5);
        assert!(w.computer_warhead_immune(srv, pc));
        srv.identity_mut(scp).unwrap().position = [0., -500., 0.];
        assert!(!w.computer_warhead_immune(srv, pc));
    }

    #[test]
    fn base_rewards_follow_teams() {
        assert_eq!(base_reward(Role::FacilityGuard), Some(30));
        assert_eq!(base_reward(Role::NtfCaptain), Some(50));
        assert_eq!(base_reward(Role::Flamingo), Some(15));
        assert_eq!(base_reward(Role::Scp173), None);
    }
}
