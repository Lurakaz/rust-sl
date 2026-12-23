//! Live movement inputs from the Player effects SyncList.
use super::MovementModifiers;
use crate::{state::PlayerEffectsController, World};

/// Player prefab 6898, PlayerEffectsController.Awake order without holiday effects.
#[repr(usize)]
#[derive(Clone, Copy)]
pub enum MovementEffect {
    Asphyxiated = 3,
    Scp1344 = 4,
    Concussed = 9,
    PocketCorroding = 11,
    Disabled = 14,
    Ensnared = 15,
    Exhausted = 16,
    Invigorated = 20,
    Scp207 = 22,
    Invisible = 23,
    Sinkhole = 24,
    Stained = 25,
    RainbowTaste = 27,
    MovementBoost = 30,
    Vitality = 31,
    Traumatized = 32,
    CardiacArrest = 33,
    Strangled = 38,
    Ghostly = 39,
    Slowness = 42,
    Lightweight = 48,
    HeavyFooted = 49,
    Hexed = 56,
    Grappled = 57,
    BarbedWire = 58,
    AntiScp207 = 59,
    Rappelling = 60,
    Marshmallow = 61,
    Scp559 = 63,
    SugarRush = 66,
    Prismatic = 68,
    Metal = 69,
    SugarCrave = 71,
    WhiteCandy = 75,
    SlowMetabolism = 76,
}

impl PlayerEffectsController {
    pub(super) fn movement(&self, mut m: MovementModifiers, stamina: f32) -> MovementModifiers {
        use MovementEffect::*;
        let intensity = |effect: MovementEffect| self.values[effect as usize] as usize;
        let active = |effect| intensity(effect) != 0;
        if active(Asphyxiated) {
            m.regen = 0.;
        }
        m.scp1344 |= active(Scp1344);
        if active(PocketCorroding) {
            m.speed *= 0.75;
            m.sprint_disabled = true;
        }
        if active(Disabled) {
            m.speed *= 1. - 0.2 * [1., 0.6, 0.4, 0.35][intensity(RainbowTaste).min(3)];
        }
        if active(Ensnared) {
            m.limit = 0.;
            m.sprint_disabled = true;
        }
        if active(Exhausted) {
            m.regen *= if stamina < 0.5 { 0.5 } else { 0. };
        }
        if active(Invigorated) || active(Scp207) {
            m.usage = 0.;
        }
        m.speed *= [1., 1.15, 1.3, 1.45][intensity(Scp207).min(3)];
        m.invisible |= active(Invisible);
        m.ghostly |= active(Ghostly);
        for effect in [Sinkhole, Stained] {
            if active(effect) {
                m.speed *= 0.8;
                m.sprint_disabled = true;
            }
        }
        m.speed *= (100. + intensity(MovementBoost) as f32) / 100.;
        if active(CardiacArrest) {
            m.usage *= 3.;
        }
        if active(Strangled) {
            m.limit = m.limit.min(self.strangle_limit);
            m.sprint_disabled = true;
        }
        m.speed *= 1. - intensity(Slowness) as f32 * 0.01;
        m.sprint_disabled |= intensity(Slowness) == 100;
        m.jump *= (1. + intensity(Lightweight) as f32 * 0.01)
            * (1. - intensity(HeavyFooted) as f32 * 0.01).max(0.);
        if active(Hexed) {
            m.usage *= 1.2;
        }
        if active(BarbedWire) {
            m.jump *= 0.5;
            m.speed *= 0.5;
            m.limit = m.limit.min(1.);
            m.sprint_disabled = true;
        }
        if !active(Vitality) {
            m.speed *= [1., 0.95, 0.85][intensity(AntiScp207).min(2)];
        }
        if active(Marshmallow) {
            m.speed *= 1.55;
            m.sprint_disabled = true;
        }
        if active(Scp559) {
            m.speed *= 1.05;
            m.usage *= 0.5;
        }
        if active(SugarRush) {
            m.usage = 0.;
            m.speed *= 1.5;
        }
        if active(Prismatic) {
            m.speed *= 1.05;
        }
        m.metal = active(Metal);
        if m.metal {
            m.speed *= 0.75;
        }
        if active(SugarCrave) {
            m.usage = 0.;
            m.regen = 0.;
        }
        // WhiteCandy.ProcessColliders phases through doors like SCP-106.
        m.ghost_candy = active(WhiteCandy);
        if active(SlowMetabolism) {
            m.speed *= 0.9;
        }
        if active(Rappelling) {
            m.speed = 0.;
            m.limit = 0.;
            m.sprint_disabled = true;
        }
        m
    }
}

impl World {
    pub fn set_movement_effect(&mut self, id: u32, effect: MovementEffect, intensity: u8) {
        let index = effect as usize;
        if self
            .get::<PlayerEffectsController>(id, 2)
            .is_some_and(|c| c.values[index] != intensity)
        {
            self.edit::<PlayerEffectsController>(id, 2, 1)
                .change(index, intensity);
        }
    }
    pub fn set_strangle_limit(&mut self, id: u32, limit: f32) {
        if self.get::<PlayerEffectsController>(id, 2).is_some() {
            self.edit::<PlayerEffectsController>(id, 2, 0)
                .strangle_limit = limit.clamp(0., 5.);
        }
    }
    pub fn set_inventory_sprint_lock(&mut self, id: u32, locked: bool) {
        if let Some(m) = self.movement.motors.get_mut(&id) {
            m.inventory_sprint_lock = locked;
        }
    }
}
