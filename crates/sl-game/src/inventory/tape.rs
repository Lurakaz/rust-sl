//! TapeItem (ItemType.SCP1507Tape) and Scp1507Spawner: the tape turns its user
//! into the Alpha flamingo and the waiting spectators into its flock.
use super::{firearms::autosync, ItemType, World};
use crate::{
    blockers::blocked::ITEM_PRIMARY_ACTION,
    roles::{PlayerRoleManager, RoleChangeReason, RoleTypeId as Role},
};
use sl_core::Server;
use std::collections::HashMap;

/// TapeItem.DestroyTime.
const DESTROY_TIME: f32 = 7.6;
/// Scp1507Spawner constants.
const SPAWN_ANIM_DELAY: f32 = 5.;
const MIN_SPECTATORS: f32 = 0.3;
const MIN_SPAWN_DELAY: f32 = 7.;
const MAX_SPAWN_DELAY: f32 = 180.;
const POST_DETONATION_SPAWNPOINT: [f32; 3] = [124., 288.85, 27.];
/// ElevatorGroup.Nuke01 and Nuke02.
const NUKE_ELEVATORS: &[i32] = &[6, 8];
/// RoleSpawnFlags.UseSpawnpoint.
const USE_SPAWNPOINT: u8 = 2;

/// Scp1507Spawner.State.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Idle,
    WaitForRespawnCycle,
    WaitForSpectators,
    Spawning,
    Spawned,
}

#[derive(Default)]
pub(super) struct Tapes {
    state: State,
    alpha: u32,
    elapsed: f32,
    /// TapeItem._remainingDestroy of the tapes being used.
    using: HashMap<u16, f32>,
}

impl World {
    /// TapeItem.ServerProcessCmd.
    pub(super) fn tape_command(&mut self, srv: &mut Server, id: u32, serial: u16) {
        if self.held_serial(id) != serial
            || self.inventory.tapes.using.contains_key(&serial)
            || self.has_block(id, ITEM_PRIMARY_ACTION)
        {
            return;
        }
        let tapes = &mut self.inventory.tapes;
        let success = tapes.state == State::Idle;
        tapes.using.insert(serial, DESTROY_TIME);
        if success {
            (tapes.alpha, tapes.elapsed, tapes.state) = (id, 0., State::WaitForRespawnCycle);
        }
        self.send_to_ready(srv, autosync(serial, ItemType::SCP1507Tape, success.into(), &[]).as_slice());
    }

    /// TapeItem.AllowHolster.
    pub(super) fn tape_allow_holster(&self, serial: u16) -> bool {
        !self.inventory.tapes.using.contains_key(&serial)
    }

    pub(super) fn tape_removed(&mut self, serial: u16) {
        self.inventory.tapes.using.remove(&serial);
    }

    /// TapeItem.EquipUpdate.
    pub(super) fn tape_equip_update(&mut self, srv: &mut Server, id: u32, serial: u16, dt: f32) {
        let Some(left) = self.inventory.tapes.using.get_mut(&serial) else {
            return;
        };
        *left -= dt;
        if *left <= 0. {
            self.inventory.tapes.using.remove(&serial);
            self.server_remove_item(srv, id, serial);
        }
    }

    /// Scp1507Spawner.OnPlayerRemoved, subscribed only while a spawn is pending.
    pub(crate) fn tape_left(&mut self, id: u32) {
        let t = &mut self.inventory.tapes;
        if t.alpha == id && t.state != State::Spawned {
            t.state = State::Idle;
        }
    }

    /// Scp1507Spawner.ValidatePlayer.
    fn joins_flock(&self, id: u32) -> bool {
        id != self.inventory.tapes.alpha && self.current_role(id).is_some_and(|r| r.role == Role::Spectator)
    }

    /// Scp1507Spawner.Update.
    pub(super) fn update_flamingo_spawner(&mut self, srv: &mut Server, dt: f32) {
        let t = &mut self.inventory.tapes;
        if matches!(t.state, State::Idle | State::Spawned) {
            return;
        }
        t.elapsed += dt;
        let (elapsed, state) = (t.elapsed, t.state);
        match state {
            State::WaitForRespawnCycle if self.waves_idle() => {
                self.inventory.tapes.state = State::WaitForSpectators;
                self.reset_wave_timers(srv);
            }
            State::WaitForSpectators if elapsed >= MIN_SPAWN_DELAY => {
                let hubs = self.hub_ids();
                let ready = hubs.iter().filter(|&&id| self.joins_flock(id)).count() as f32;
                let others = hubs.len() as f32 - 2.;
                let ratio = if others <= 0. { 1. } else { ready / others };
                if ratio >= MIN_SPECTATORS || elapsed >= MAX_SPAWN_DELAY {
                    let t = &mut self.inventory.tapes;
                    (t.elapsed, t.state) = (0., State::Spawning);
                    let alpha = t.alpha;
                    // Only the Christmas player prefab carries it.
                    self.server_set_effect(alpha, super::effects::index::BECOMING_FLAMINGO, 1);
                }
            }
            State::Spawning if elapsed >= SPAWN_ANIM_DELAY => self.spawn_flamingos(srv),
            _ => {}
        }
    }

    /// Scp1507Spawner.Spawn.
    fn spawn_flamingos(&mut self, srv: &mut Server) {
        self.inventory.tapes.state = State::Spawned;
        let alpha = self.inventory.tapes.alpha;
        self.server_drop_everything(srv, alpha);
        self.spawn_flamingo(srv, alpha, Role::AlphaFlamingo);
        for id in self.hub_ids() {
            if self.joins_flock(id) {
                self.spawn_flamingo(srv, id, Role::Flamingo);
            }
        }
        self.evacuate_lifts(NUKE_ELEVATORS);
    }

    fn spawn_flamingo(&mut self, srv: &mut Server, id: u32, role: Role) {
        let mut new = PlayerRoleManager { role, reason: RoleChangeReason::ItemUsage, ..Default::default() };
        // Detonated or DeadmanSwitch.IsSequenceActive.
        let destroyed = self.warhead.detonated || self.warhead.deadman_active;
        if destroyed {
            new.flags &= !USE_SPAWNPOINT;
        }
        self.server_set_role(srv, id, new);
        if destroyed {
            self.override_position(srv, id, POST_DETONATION_SPAWNPOINT);
            self.override_fpc_rotation(srv, id, [0.; 2]);
            if let Some(door) = self.doors.named("ESCAPE_FINAL") {
                self.door_set_target(door, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory::AUTOSYNC, test_support::Lobby};

    #[tokio::test]
    async fn the_alpha_turns_into_a_flamingo_at_christmas() {
        use crate::{inventory::effects::index::BECOMING_FLAMINGO, state::PlayerEffectsController};
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.world.edit::<PlayerEffectsController>(a, 2, 1).holiday = crate::Holiday::Christmas;
        l.set_role(a, Role::ClassD);
        let t = &mut l.world.inventory.tapes;
        (t.alpha, t.state, t.elapsed) = (a, State::WaitForSpectators, MIN_SPAWN_DELAY);
        l.world.update_flamingo_spawner(&mut l.server, 0.1);
        let intensity = |l: &Lobby| l.world.get::<PlayerEffectsController>(a, 2).unwrap().values[BECOMING_FLAMINGO];
        assert_eq!(intensity(&l), 1);
        l.set_role(a, Role::Scientist);
        assert_eq!(intensity(&l), 1, "only the flock clears it");
        l.set_role(a, Role::AlphaFlamingo);
        assert_eq!(intensity(&l), 0);
    }

    #[tokio::test]
    async fn a_tape_spawns_the_flock_once() {
        let mut l = Lobby::new(3, Default::default()).await;
        l.world.holiday = crate::Holiday::Christmas;
        let [a, b, c] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::ClassD);
        l.set_role(b, Role::Spectator);
        l.set_role(c, Role::Scientist);
        let kind = ItemType::SCP1507Tape;
        let serial = l.world.server_add_item(&mut l.server, a, kind).unwrap();
        l.world.process_autosync(&mut l.server, a, serial, kind as u8, &[]);
        assert_eq!(l.world.inventory.tapes.state, State::Idle, "the tape isn't held");
        l.world.server_select_item(&mut l.server, a, serial);
        l.drain();
        l.world.process_autosync(&mut l.server, a, serial, kind as u8, &[]);
        l.world.process_autosync(&mut l.server, a, serial, kind as u8, &[]);
        let sent = l.outgoing(c, AUTOSYNC);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][2..], [serial as u8, (serial >> 8) as u8, kind as u8, 1, 1]);
        l.world.server_select_item(&mut l.server, a, 0);
        assert_eq!(l.world.held_serial(a), serial);

        l.world.update_flamingo_spawner(&mut l.server, 6.);
        l.world.update_flamingo_spawner(&mut l.server, 0.5);
        assert_eq!(l.world.inventory.tapes.state, State::WaitForSpectators);
        l.world.update_flamingo_spawner(&mut l.server, 0.5);
        assert_eq!(l.world.inventory.tapes.state, State::Spawning);
        l.world.tape_equip_update(&mut l.server, a, serial, 7.6);
        assert!(l.world.inventory(a).unwrap().items.get(serial).is_none());
        l.world.update_flamingo_spawner(&mut l.server, 5.);
        let role = |l: &Lobby, id| l.world.current_role(id).unwrap().role;
        assert_eq!(role(&l, a), Role::AlphaFlamingo);
        assert_eq!(role(&l, b), Role::Flamingo);
        assert_eq!(role(&l, c), Role::Scientist);

        // The spawner stays Spawned, so the next tape fails.
        let serial = l.world.server_add_item(&mut l.server, c, kind).unwrap();
        l.world.server_select_item(&mut l.server, c, serial);
        l.drain();
        l.world.process_autosync(&mut l.server, c, serial, kind as u8, &[]);
        assert_eq!(l.outgoing(c, AUTOSYNC)[0][6], 0);
    }

    #[tokio::test]
    async fn the_alpha_leaving_cancels_the_spawn() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.world.inventory.tapes = Tapes { state: State::WaitForSpectators, alpha: a, ..Default::default() };
        l.world.tape_left(a + 1);
        assert_eq!(l.world.inventory.tapes.state, State::WaitForSpectators);
        l.world.tape_left(a);
        assert_eq!(l.world.inventory.tapes.state, State::Idle);
    }
}
