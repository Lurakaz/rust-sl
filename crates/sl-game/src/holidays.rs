//! MapGeneration.Holidays: the HolidaySpawner and what it puts on the map.
mod scp2536;
mod scp559;
mod scp956;

pub(crate) use scp956::HAS_CANDY;
use crate::{layout::Random, Holiday, World};
use sl_core::Server;

#[derive(Default)]
pub(crate) struct Holidays {
    cake: Option<scp559::Cake>,
    pinata: Option<scp956::Pinata>,
    tree: Option<scp2536::Tree>,
    /// The static Scp956Pinata._hasBeenGiftSpawned, never cleared.
    gift_spawned: bool,
    pub(crate) tape: Tape,
}
/// The statics of TapeGift.
pub(crate) struct Tape {
    chance: f32,
    can_spawn: bool,
    /// LastGiven, on the server's clock.
    last_given: f64,
}
impl Tape {
    const BASE_CHANCE: f32 = 30.;
    /// TapeGift on SeedSynchronizer.OnGenerationFinished.
    fn roll(&mut self, seed: i32) {
        const INCREMENT: f32 = 20.;
        self.can_spawn = f64::from(self.chance) >= Random::new(seed).double() * 100.;
        if !self.can_spawn {
            self.chance += INCREMENT;
        }
    }
    pub(crate) fn given(&mut self, now: f64) {
        (self.chance, self.last_given) = (Self::BASE_CHANCE, now);
    }
    /// The timing half of TapeGift.CanBeGranted.
    pub(crate) fn ready(&self, round: f64, now: f64) -> bool {
        self.can_spawn && round >= 8. * 60. && now - self.last_given >= 2. * 60.
    }
}
impl Default for Tape {
    fn default() -> Self {
        Self { chance: Self::BASE_CHANCE, can_spawn: false, last_given: 0. }
    }
}
impl Holidays {
    /// The statics that outlive the facility scene.
    pub(crate) fn carry(self) -> Self {
        Self { gift_spawned: self.gift_spawned, tape: self.tape, ..Default::default() }
    }
}

impl World {
    /// HolidaySpawner.Start: one roll per available spawnable of its list.
    pub(crate) fn spawn_holidays(&mut self, srv: &mut Server, seed: i32) {
        const CHANCE_OVERRIDE_SEED: i32 = 53845;
        /// BaseSpawnChance of "SCP-559 & SCP-956 Group".
        const GROUP_CHANCE: f64 = 50.;
        self.holidays = std::mem::take(&mut self.holidays).carry();
        self.holidays.tape.roll(seed);
        if !matches!(self.holiday, Holiday::Christmas) {
            return;
        }
        let mut random = Random::new(seed);
        if random.double() * 100. < GROUP_CHANCE || seed == CHANCE_OVERRIDE_SEED {
            self.spawn_cake(srv);
            self.spawn_pinata(srv);
        }
        // The tree's BaseSpawnChance is 100.
        self.spawn_tree(srv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[tokio::test]
    async fn the_seed_decides_what_spawns() {
        for seed in [1, 2, 53845] {
            let l = Lobby::christmas(1, seed).await;
            let roll = Random::new(seed).double() * 100.;
            assert_eq!(l.world.holidays.cake.is_some(), roll < 50. || seed == 53845, "{seed}");
            assert_eq!(l.world.holidays.pinata.is_some(), l.world.holidays.cake.is_some());
            assert!(l.world.has_tree());
        }
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 53845);
        assert!(l.world.holidays.cake.is_none() && !l.world.has_tree());
    }

    #[test]
    fn tape_chances_grow_until_it_is_given() {
        let mut tape = Tape::default();
        let high = (1..).find(|&s| (55.0..69.).contains(&(Random::new(s).double() * 100.))).unwrap();
        for ready in [false, false, true] {
            tape.roll(high);
            assert_eq!(tape.can_spawn, ready);
        }
        assert!(tape.ready(480., 120.) && !tape.ready(479., 120.) && !tape.ready(480., 119.));
        tape.given(500.);
        tape.roll(high);
        assert!(!tape.can_spawn);
    }
}
