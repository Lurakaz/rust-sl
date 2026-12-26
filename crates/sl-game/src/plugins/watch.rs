//! Events about changes nobody announces: the game compares every frame with the one before.
use super::{ev, facility::tint_of, finite};
use crate::{movement::Scp096State as Rage, state::PlayerEffectsController, World};
use sl_core::Server;
use sl_plugin::{
    api::{Door, Elevator, Player, Room},
    types::{DoorLock, Effect, ElevatorSequence, FacilityZone, MovementState, Scp096State},
};

/// Component index of PlayerEffectsController.
const EFFECTS: usize = 2;

/// The last known value. The first look at something changes nothing.
#[derive(Clone, Copy)]
struct Last<T>(Option<T>);
impl<T> Default for Last<T> {
    fn default() -> Self {
        Self(None)
    }
}
impl<T: Copy + PartialEq> Last<T> {
    /// Takes the value of this frame and returns the old one if it was another.
    fn look(&mut self, now: T) -> Option<T> {
        self.0.replace(now).filter(|old| *old != now)
    }
}

/// What a player did in the last frame. Only what a plugin listens to is kept.
#[derive(Default)]
pub(crate) struct Seen {
    jumps: bool,
    movement: Last<u8>,
    room: Last<Option<usize>>,
    zone: Last<u8>,
    spectating: Last<Option<u32>>,
    rage: Last<Scp096State>,
    effects: Vec<u8>,
}
/// The state of the map in the last frame, by index.
#[derive(Default)]
pub(crate) struct Facility {
    locks: Vec<Last<u16>>,
    lifts: Vec<Last<i32>>,
    lights: Vec<Last<bool>>,
    colors: Vec<Last<[f32; 4]>>,
}

/// Looks at every element of a list and returns the changed ones with their old value.
fn changes<T: Copy + PartialEq>(last: &mut Vec<Last<T>>, now: impl Iterator<Item = T>) -> Vec<(usize, T, T)> {
    let mut changed = Vec::new();
    for (i, value) in now.enumerate() {
        if last.len() <= i {
            last.push(Last::default());
        }
        changed.extend(last[i].look(value).map(|old| (i, old, value)));
    }
    changed
}

impl World {
    /// The room of somebody alive. SCP-079 is where it looks.
    pub(crate) fn player_room(&self, srv: &Server, id: u32) -> Option<usize> {
        if !self.current_role(id)?.role.is_alive() {
            return None;
        }
        let position = self.camera_position(id).or_else(|| srv.identity(id).map(|i| i.position))?;
        self.layout.room_at(position)
    }

    pub(super) fn watch_players(&mut self, srv: &mut Server) {
        let jumps = self.wants::<ev::PlayerJumped>();
        let movement = self.wants::<ev::PlayerChangedMovement>();
        let rooms = self.wants::<ev::PlayerChangedRoom>();
        let zones = self.wants::<ev::PlayerChangedZone>();
        let spectators = self.wants::<ev::PlayerChangedSpectator>();
        let rage = self.wants::<ev::Scp096ChangedState>();
        let effects = self.wants::<ev::PlayerUpdatingEffect>() || self.wants::<ev::PlayerUpdatedEffect>();
        let mut before = std::mem::take(&mut self.plugins.seen);
        if !(jumps || movement || rooms || zones || spectators || rage || effects) {
            return;
        }
        for id in self.hub_ids() {
            let player = Player(id);
            let mut last = before.remove(&id).unwrap_or_default();
            let mut seen = Seen::default();
            if jumps {
                let jumped = self.take_jump(id);
                seen.jumps = true;
                if let Some(strength) = jumped.filter(|_| last.jumps) {
                    tell!(self, srv, PlayerJumped { player, strength });
                }
            }
            if let Some(state) = self.motor_state(id).filter(|_| movement) {
                let old = last.movement.look(state);
                seen.movement = last.movement;
                if let Some(old) = old {
                    let named = |s: u8| MovementState::from_index(s.into()).unwrap_or_default();
                    tell!(self, srv, PlayerChangedMovement { player, old: named(old), state: named(state) });
                }
            }
            if rooms || zones {
                let room = self.player_room(srv, id);
                let zone = room.map_or(0, |i| self.layout.room_info(i).0);
                if let Some(old) = last.room.look(room) {
                    let handle = |i: Option<usize>| i.map(|i| Room(i as u32));
                    tell!(self, srv, PlayerChangedRoom { player, old: handle(old), room: handle(room) });
                }
                if let Some(old) = last.zone.look(zone) {
                    let named = |z: u8| FacilityZone::from_index(z.into()).unwrap_or_default();
                    tell!(self, srv, PlayerChangedZone { player, old: named(old), zone: named(zone) });
                }
                (seen.room, seen.zone) = (last.room, last.zone);
            }
            if spectators {
                let target = self.deaths.spectating.get(&id).copied().filter(|&t| t != 0);
                let old = last.spectating.look(target);
                seen.spectating = last.spectating;
                if let Some(old) = old {
                    tell!(self, srv, PlayerChangedSpectator { player, old: old.map(Player), target: target.map(Player) });
                }
            }
            if let Some(state) = self.rage_096(id).filter(|_| rage).map(|state| match state {
                Rage::Calm | Rage::TryingNotToCry => Scp096State::Docile,
                Rage::Distressed => Scp096State::Distressed,
                Rage::Enraged | Rage::Charging | Rage::PryingGate => Scp096State::Enraged,
                Rage::Calming => Scp096State::Calming,
            }) {
                let changed = last.rage.look(state).is_some();
                seen.rage = last.rage;
                if changed {
                    tell!(self, srv, Scp096ChangedState { player, state });
                }
            }
            if effects {
                seen.effects = self.watch_effects(srv, id, last.effects);
            }
            self.plugins.seen.insert(id, seen);
        }
    }

    /// Shows the effects that changed since `last` and returns what they are now.
    fn watch_effects(&mut self, srv: &mut Server, id: u32, last: Vec<u8>) -> Vec<u8> {
        let player = Player(id);
        let Some(now) = self.get::<PlayerEffectsController>(id, EFFECTS).map(|e| &e.values) else {
            return Vec::new();
        };
        if *now == last {
            return last;
        }
        if last.is_empty() {
            return now.clone();
        }
        let changed: Vec<_> = last.iter().zip(now).enumerate().filter(|(_, (old, new))| old != new).collect();
        let changed: Vec<_> = changed.into_iter().map(|(i, (&old, &new))| (i, old, new)).collect();
        for (index, old, intensity) in changed {
            let Some(effect) = Effect::from_index(index) else { continue };
            let seconds = self.get::<PlayerEffectsController>(id, EFFECTS).map_or(0., |e| e.time_left(index));
            let asked = ask!(self, srv, PlayerUpdatingEffect { player, effect, old, intensity, seconds });
            let Some(asked) = asked else {
                self.edit::<PlayerEffectsController>(id, EFFECTS, 1).set_intensity(index, old);
                continue;
            };
            let (intensity, seconds) = if (asked.intensity, asked.seconds) == (intensity, seconds) {
                (intensity, seconds)
            } else {
                let seconds = finite(asked.seconds).max(0.);
                let effects = self.edit::<PlayerEffectsController>(id, EFFECTS, 1);
                effects.timed_state(index, asked.intensity, seconds);
                (effects.values[index], seconds)
            };
            tell!(self, srv, PlayerUpdatedEffect { player, effect, old, intensity, seconds });
        }
        self.get::<PlayerEffectsController>(id, EFFECTS).map(|e| e.values.clone()).unwrap_or_default()
    }

    pub(super) fn watch_facility(&mut self, srv: &mut Server) {
        let mut last = std::mem::take(&mut self.plugins.facility);
        let mut seen = Facility::default();
        if self.wants::<ev::DoorLockChanged>() {
            let now = self.doors.list.iter().map(|d| d.vars.locks);
            for (i, old, locks) in changes(&mut last.locks, now) {
                tell!(self, srv, DoorLockChanged { door: Door(i as u32), old: DoorLock(old), locks: DoorLock(locks) });
            }
            seen.locks = last.locks;
        }
        if self.wants::<ev::ElevatorChanged>() {
            let now = self.layout.elevators.iter().map(|e| e.sequence());
            for (i, old, sequence) in changes(&mut last.lifts, now) {
                let named = |s: i32| ElevatorSequence::from_index(s as usize).unwrap_or_default();
                let elevator = Elevator(i as u32);
                tell!(self, srv, ElevatorChanged { elevator, old: named(old), sequence: named(sequence) });
            }
            seen.lifts = last.lifts;
        }
        if self.wants::<ev::RoomLightsChanged>() {
            let now = (0..self.light_count()).map(|i| self.light_info(i).2);
            for (i, _, on) in changes(&mut last.lights, now) {
                let room = Room(self.light_info(i).1 as u32);
                tell!(self, srv, RoomLightsChanged { room, on });
            }
            seen.lights = last.lights;
        }
        if self.wants::<ev::RoomColorChanged>() {
            let now = (0..self.light_count()).map(|i| self.light_color(i));
            for (i, _, color) in changes(&mut last.colors, now) {
                let room = Room(self.light_info(i).1 as u32);
                tell!(self, srv, RoomColorChanged { room, color: tint_of(color) });
            }
            seen.colors = last.colors;
        }
        self.plugins.facility = seen;
    }
}
