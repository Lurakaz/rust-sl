//! Server behaviour of the holiday status effects: the ones the haunted SCP-330
//! candies grant and those of SCP-559 and SCP-956 (CustomPlayerEffects, IHolidayEffect).
use super::{effects::index::*, World};
use crate::{
    damage::{translations, DamageHandler, Kind},
    layout::geometry::{ATTACK, VISION},
    roles::is_enemy,
    stats::StatId,
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{message_id, NetworkWriter};

const PRISMATIC_BREAK: &str = "CustomPlayerEffects.Prismatic+BreakMessage";
const WALK_THROUGH: &str = "CustomPlayerEffects.GhostlyWalkThroughMessage";
/// SugarHigh.MaxHealthAddition and DisableTime.
const SUGAR_HEALTH: f32 = 200.;
const SUGAR_DECAY_TIME: f32 = 10.;
/// SugarCrave.StaminaUseRate.
const CRAVE_STAMINA: f32 = 1. / 15.;
/// Prismatic.DamageImmunityTime and TeslaImmunityTime.
const PRISMATIC_IMMUNITY: f64 = 0.25;
const PRISMATIC_TESLA_IMMUNITY: f64 = 2.;
/// ExplosionType.Custom.
const EXPLOSION_CUSTOM: u8 = 6;

/// Fields of the effect components of one player.
#[derive(Default)]
pub(super) struct State {
    /// The role changed since the last update: OnRoleChanged cleared the
    /// effects, and nothing of their Disabled hooks survives it.
    pub(super) reset: bool,
    /// The evil AHP process waiting for the MarshmallowItem of this candy.
    pub(super) evil: Option<i32>,
    /// MarshmallowEffect.IntensityChanged already ran for byte.MaxValue.
    pub(super) turning_back: bool,
    /// Spicy._vfxTimer.
    breath: u32,
    /// Prismatic._lastSaveTime.
    saved: Option<f64>,
    /// SugarHigh._cachedMaxHealth.
    sugar_max: Option<f32>,
    /// SugarHigh._disabledCounter while _beingDisabled.
    sugar_decay: Option<f32>,
    /// WhiteCandy._inDoor and _rateLimit.
    in_door: bool,
    walk_through: Option<f64>,
    /// Scp559Effect._state.
    shrunk: f32,
    /// Scp956Target._activeTime.
    hunted: f32,
    /// Whether Scp956Target joined the interaction blockers.
    frozen: bool,
}

impl World {
    pub(super) fn holiday_state(&mut self, id: u32) -> &mut State {
        &mut self.inventory.effects.players.entry(id).or_default().holiday
    }

    /// What Scp559Effect.UpdateSize multiplies the character model by.
    pub(crate) fn cake_scale(&self, id: u32) -> f32 {
        const SCALE_REDUCTION: f32 = 0.75;
        let shrunk = self.inventory.effects.players.get(&id).map_or(0., |p| p.holiday.shrunk);
        1. + (SCALE_REDUCTION - 1.) * shrunk
    }

    /// Scp956Target.IsAffected. NetworkTime.rtt is zero on the server.
    pub(crate) fn caught_by_pinata(&self, id: u32) -> bool {
        let delay = match self.effect(id, SCP956_TARGET) {
            0 => return false,
            crate::holidays::HAS_CANDY => 10.,
            _ => 2.2,
        };
        self.inventory.effects.players.get(&id).is_some_and(|p| p.holiday.hunted > delay)
    }
    pub(crate) fn frozen_by_pinata(&self, id: u32) -> bool {
        self.inventory.effects.players.get(&id).is_some_and(|p| p.holiday.frozen)
    }

    /// StatusEffectBase.OnRoleChanged of the effects with server state.
    pub(crate) fn holiday_effects_role_changed(&mut self, id: u32) {
        if let Some(p) = self.inventory.effects.players.get_mut(&id) {
            p.holiday = State { reset: true, ..Default::default() };
        }
    }

    /// StatusEffectBase.Enabled overrides.
    pub(super) fn holiday_effect_enabled(&mut self, srv: &mut Server, id: u32, index: usize) {
        let now = self.inventory.usables.time;
        let human = self.current_role(id).is_some_and(|r| r.role.is_human());
        // The three candies that restyle the player exclude each other.
        if matches!(index, METAL | ORANGE_CANDY | WHITE_CANDY) {
            for other in [METAL, ORANGE_CANDY, WHITE_CANDY] {
                if other != index {
                    self.server_set_effect(id, other, 0);
                }
            }
        }
        match index {
            SPICY => self.holiday_state(id).breath = 0,
            SCP956_TARGET => self.pinata_targeted(),
            MARSHMALLOW => self.become_marshmallow(srv, id),
            SUGAR_RUSH | SUGAR_CRAVE if self.stats(id).is_some() => {
                let stats = self.stats_mut(id);
                if index == SUGAR_CRAVE {
                    stats.kill_all_ahp();
                    stats.add_ahp_process(450., 450., 0., 1., 0., false);
                }
                let max = stats.max(StatId::Stamina);
                stats.set(StatId::Stamina, max, now);
            }
            SUGAR_HIGH if human => {
                // ServerResetRemaining.
                let state = self.holiday_state(id);
                if let (Some(elapsed), Some(cached)) = (state.sugar_decay.take(), state.sugar_max) {
                    let stats = self.stats_mut(id);
                    let left = SUGAR_HEALTH * (1. - elapsed / SUGAR_DECAY_TIME);
                    let max = (stats.max(StatId::Health) - left).max(cached);
                    stats.set_max(StatId::Health, max, now);
                    let health = stats.cur(StatId::Health).min(max);
                    stats.set(StatId::Health, health, now);
                }
                let stats = self.stats_mut(id);
                let max = stats.max(StatId::Health);
                stats.set_max(StatId::Health, max + SUGAR_HEALTH, now);
                stats.heal(SUGAR_HEALTH);
                self.holiday_state(id).sugar_max = Some(max);
            }
            WHITE_CANDY => {
                self.wear_armor(srv, id, false);
                // WhiteCandy.FlickerLights.
                let room = srv.identity(id).and_then(|i| self.layout.room_at(i.position));
                if let Some(room) = room.filter(|_| self.movement.active(id)) {
                    self.overcharge_lights(room, 0.02);
                }
            }
            _ => {}
        }
    }

    /// StatusEffectBase.Disabled overrides.
    pub(super) fn holiday_effect_disabled(&mut self, srv: &mut Server, id: u32, index: usize) {
        if self.holiday_state(id).reset {
            return;
        }
        match index {
            SUGAR_HIGH if self.current_role(id).is_some_and(|r| r.role.is_human()) => {
                self.holiday_state(id).sugar_decay = Some(0.);
            }
            MARSHMALLOW => self.leave_marshmallow(srv, id),
            SUGAR_CRAVE if self.stats(id).is_some() => {
                self.stats_mut(id).kill_all_ahp();
                if !matches!(self.effect(id, MARSHMALLOW), 0 | u8::MAX) {
                    self.set_timed_effect(id, MARSHMALLOW, u8::MAX, 1.1);
                }
            }
            WHITE_CANDY => {
                self.wear_armor(srv, id, true);
                self.set_timed_effect(id, TEMPORARY_BYPASS, 2, 3.);
            }
            _ => {}
        }
    }

    /// TickingEffectBase.OnTick.
    pub(super) fn holiday_effect_tick(&mut self, srv: &mut Server, id: u32, index: usize) {
        match index {
            PRISMATIC => self.stats_mut(id).heal(5.),
            SUGAR_HIGH => {
                let known = self.holiday_state(id).sugar_max.is_some();
                if known && self.stats(id).is_some_and(|s| s.cur(StatId::Health) >= 100.) {
                    self.stats_mut(id).heal(6.);
                }
            }
            SLOW_METABOLISM => {
                let tired = self.stats(id).is_some_and(|s| s.cur(StatId::Stamina) <= 0.3);
                self.set_effect_intensity(id, SLOW_METABOLISM, 1 + u8::from(tired));
            }
            SPICY => self.breathe_fire(srv, id),
            _ => {}
        }
    }

    /// Spicy.OnTick.
    fn breathe_fire(&mut self, srv: &mut Server, id: u32) {
        let state = self.holiday_state(id);
        state.breath += 1;
        if state.breath <= 4 || !self.movement.active(id) {
            return;
        }
        let Some((_, rotation)) = self.camera_pose(srv, id) else {
            return;
        };
        let (Some(from), Some(role)) = (srv.identity(id).map(|i| i.position), self.current_role(id).map(|r| r.role))
        else {
            return;
        };
        let forward = rotation * Vector::z();
        let mut hit = false;
        for target in self.hub_ids() {
            if target == id || !self.movement.active(target) {
                continue;
            }
            let (Some(at), Some(victim)) =
                (srv.identity(target).map(|i| i.position), self.current_role(target).map(|r| r.role))
            else {
                continue;
            };
            let delta = Vector::from(at) - Vector::from(from);
            let distance = delta.norm();
            let dot = if distance == 0. { 0. } else { delta.dot(&forward) / distance };
            if distance > 5.
                || !self.role_damageable(role, victim)
                || !(distance < 0.7 || dot >= 0.75)
                || self.layout.scene.obstructed(from, at, ATTACK)
            {
                continue;
            }
            let burned = self.effect(target, BURNED).max(1);
            self.set_timed_effect(target, BURNED, burned, 60.);
            let hume = self.stats(target).map_or(0., |s| s.cur(StatId::HumeShield));
            let damage = if 45. < hume { 45. } else { 15. + hume / 3. };
            let h = self.explosion_damage(target, self.footprint(id), [0.; 3], damage, 100, EXPLOSION_CUSTOM);
            if self.deal_damage(srv, target, h.clone()) {
                hit |= self.hitmarker_allowed(&h, target);
            }
        }
        if hit {
            self.sized_hitmarker(srv, id, 1., true);
        }
    }

    /// Update and OnEffectUpdate overrides.
    pub(super) fn update_holiday_effects(&mut self, srv: &mut Server, id: u32, dt: f32) {
        let now = self.inventory.usables.time;
        // Scp559Effect.Update with its _adjustSpeed.
        let small = f32::from(u8::from(self.effect(id, SCP559) != 0));
        let state = self.holiday_state(id);
        let step = 0.18 * dt;
        state.shrunk += (small - state.shrunk).clamp(-step, step);
        // Scp956Target.Update.
        let hunted = self.effect(id, SCP956_TARGET) != 0;
        let state = self.holiday_state(id);
        state.hunted = if hunted { state.hunted + dt } else { 0. };
        state.frozen &= hunted;
        if self.caught_by_pinata(id) {
            self.holiday_state(id).frozen = true;
            self.server_select_item(srv, id, 0);
        }
        let state = self.holiday_state(id);
        // SugarHigh.LateUpdate.
        if let (Some(elapsed), Some(cached)) = (state.sugar_decay, state.sugar_max) {
            let elapsed = elapsed + dt;
            state.sugar_decay = (elapsed < SUGAR_DECAY_TIME).then_some(elapsed);
            let stats = self.stats_mut(id);
            let max = stats.max(StatId::Health) - SUGAR_HEALTH / SUGAR_DECAY_TIME * dt;
            stats.set_max(StatId::Health, max.max(cached), now);
        }
        if self.effect(id, SUGAR_CRAVE) != 0 {
            let left = self.stats(id).map_or(0., |s| s.cur(StatId::Stamina)) - CRAVE_STAMINA * dt;
            if left < 0. {
                self.server_set_effect(id, SUGAR_CRAVE, 0);
            } else {
                self.stats_mut(id).set(StatId::Stamina, left, now);
            }
        }
        if self.effect(id, MARSHMALLOW) != 0 {
            self.turn_marshmallow_back(srv, id);
        }
        if self.effect(id, ORANGE_CANDY) != 0 {
            self.blind_witnesses(srv, id, dt);
        }
        if self.effect(id, WHITE_CANDY) != 0 {
            self.walk_through_doors(srv, id, now);
        }
    }

    /// OrangeCandy.UpdateBlindingEffect.
    fn blind_witnesses(&mut self, srv: &Server, id: u32, dt: f32) {
        let (Some(at), Some(role)) = (srv.identity(id).map(|i| i.position), self.current_role(id).map(|r| r.role))
        else {
            return;
        };
        if !self.movement.active(id) {
            return;
        }
        for other in self.hub_ids() {
            let enemy = self.current_role(other).is_some_and(|r| is_enemy(role.team(), r.role.team()));
            if other == id
                || !enemy
                || !self.movement.active(other)
                || !self.vision(srv, other, at.into(), 0.3, 60., true, Some(VISION), false)
            {
                continue;
            }
            self.add_effect_duration(other, ORANGE_WITNESS, 1, dt * 1.15);
            let near = |i: &sl_core::Identity| (Vector::from(i.position) - Vector::from(at)).norm() <= 4.4;
            if srv.identity(other).is_some_and(near) {
                self.add_effect_duration(other, FLASHED, 1, dt * 1.033_333_3);
            }
        }
    }

    /// WhiteCandy.ProcessColliders.
    fn walk_through_doors(&mut self, srv: &mut Server, id: u32, now: f64) {
        let obstacle = self.motor_obstacle(id);
        let state = self.holiday_state(id);
        if state.in_door {
            state.in_door = obstacle > 0.;
            return;
        }
        if obstacle < 0.7 {
            return;
        }
        state.in_door = true;
        if state.walk_through.is_none_or(|t| now >= t) {
            state.walk_through = Some(now + 1.2);
            self.send_position(srv, WALK_THROUGH, id);
        }
    }

    fn send_position(&self, srv: &mut Server, message: &str, id: u32) {
        let mut w = NetworkWriter::with_capacity(14);
        w.write_u16(message_id(message));
        for c in srv.identity(id).map_or([0.; 3], |i| i.position) {
            w.write_f32(c);
        }
        self.send_to_ready(srv, w.as_slice());
    }

    /// IDamageModifierEffect of Prismatic and Metal.
    pub(crate) fn holiday_damage_modifiers(&mut self, srv: &mut Server, id: u32, h: &mut DamageHandler) {
        if self.effect(id, MARSHMALLOW) != 0 {
            h.damage *= 0.75;
        }
        h.damage *= self.prismatic_modifier(srv, id, h);
        if self.effect(id, METAL) != 0 {
            let fall = matches!(h.kind, Kind::Universal(t) if t == translations::FALLDOWN);
            h.damage *= match fall {
                false => 0.2,
                true if h.damage < 35. => 0.,
                true => {
                    self.metal_landing(srv, id, h.damage);
                    0.05
                }
            };
        }
    }

    /// Prismatic.GetDamageModifier.
    fn prismatic_modifier(&mut self, srv: &mut Server, id: u32, h: &DamageHandler) -> f32 {
        let now = self.inventory.usables.time;
        let saved = self.inventory.effects.players.get(&id).and_then(|p| p.holiday.saved);
        let since = saved.map_or(f64::INFINITY, |t| now - t);
        let enabled = self.effect(id, PRISMATIC) != 0;
        let tesla = since <= PRISMATIC_TESLA_IMMUNITY;
        if !enabled && !tesla {
            return 1.;
        }
        if since <= PRISMATIC_IMMUNITY || (tesla && matches!(h.kind, Kind::Tesla { .. })) {
            return 0.;
        }
        let exempt = match &h.kind {
            Kind::Universal(t) => [translations::SCP207, translations::POCKET_DECAY].contains(t),
            // Scp939DamageType.LungeTarget.
            Kind::Scp939 { kind, .. } => *kind == 15,
            _ => false,
        };
        let Some(stats) = self.stats(id).filter(|_| enabled && !exempt) else {
            return 0.85;
        };
        let total = stats.cur(StatId::Health) + stats.cur(StatId::Ahp);
        if total > h.damage {
            return 0.85;
        }
        self.server_set_effect(id, PRISMATIC, 0);
        self.send_position(srv, PRISMATIC_BREAK, id);
        self.holiday_state(id).saved = Some(now);
        (total - 1.) / h.damage
    }

    /// Metal.OnServerProcessFall.
    fn metal_landing(&mut self, srv: &mut Server, id: u32, damage: f32) {
        let (Some(at), Some(role)) = (srv.identity(id).map(|i| i.position), self.current_role(id).map(|r| r.role))
        else {
            return;
        };
        for target in self.hub_ids() {
            let near = |i: &sl_core::Identity| (Vector::from(i.position) - Vector::from(at)).norm_squared() <= 4.;
            if target == id
                || !self.movement.active(target)
                || !self.current_role(target).is_some_and(|r| self.role_damageable(role, r.role))
                || !srv.identity(target).is_some_and(near)
            {
                continue;
            }
            let h = DamageHandler::new(Kind::GrayCandy, 80. + damage * 0.4, self.footprint(id));
            if self.deal_damage(srv, target, h) {
                self.send_effect_pulse(srv, target, METAL);
                self.sized_hitmarker(srv, id, 1., true);
            }
        }
        self.send_effect_pulse(srv, id, METAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId, test_support::Lobby, Holiday};

    async fn lobby(roles: &[RoleTypeId]) -> (Lobby, Vec<u32>) {
        let mut l = Lobby::new(roles.len(), Default::default()).await;
        l.world.holiday = Holiday::Halloween;
        let ids = l.players.clone();
        for (&id, &role) in ids.iter().zip(roles) {
            l.world.edit::<crate::state::PlayerEffectsController>(id, 2, 0).holiday = Holiday::Halloween;
            l.set_role(id, role);
        }
        run(&mut l, 0.1);
        (l, ids)
    }
    fn run(l: &mut Lobby, seconds: f32) {
        for _ in 0..(seconds / 0.05).round() as usize {
            for id in l.players.clone() {
                l.world.edit::<crate::state::PlayerEffectsController>(id, 2, 1).tick_durations(0.05);
            }
            l.world.update_usables(&mut l.server, 0.05);
        }
    }
    fn stat(l: &Lobby, id: u32, stat: StatId) -> f32 {
        l.world.stats(id).unwrap().cur(stat)
    }

    #[tokio::test]
    async fn sugar_high_raises_and_then_drains_max_health() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD]).await;
        l.world.set_timed_effect(p[0], SUGAR_HIGH, 1, 20.);
        run(&mut l, 0.1);
        let s = l.world.stats(p[0]).unwrap();
        assert_eq!((s.max(StatId::Health), s.cur(StatId::Health)), (300., 300.));
        l.world.server_set_effect(p[0], SUGAR_HIGH, 0);
        run(&mut l, 5.);
        let max = l.world.stats(p[0]).unwrap().max(StatId::Health);
        assert!((max - 200.).abs() < 3., "{max}");
        run(&mut l, 6.);
        assert_eq!(l.world.stats(p[0]).unwrap().max(StatId::Health), 100.);
    }

    #[tokio::test]
    async fn prismatic_saves_once_and_leaves_one_health() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD]).await;
        l.world.set_timed_effect(p[0], PRISMATIC, 1, 3.);
        run(&mut l, 0.1);
        let hit = |damage| DamageHandler::universal(damage, translations::POISONED);
        l.world.deal_damage(&mut l.server, p[0], hit(20.));
        assert!((stat(&l, p[0], StatId::Health) - 83.).abs() < 1e-3);
        l.world.deal_damage(&mut l.server, p[0], hit(500.));
        assert!((stat(&l, p[0], StatId::Health) - 1.).abs() < 1e-3);
        assert_eq!(l.world.effect(p[0], PRISMATIC), 0);
        assert!(!l.world.deal_damage(&mut l.server, p[0], hit(500.)));
        run(&mut l, 0.5);
        assert!(l.world.deal_damage(&mut l.server, p[0], hit(500.)));
    }

    #[tokio::test]
    async fn metal_resists_damage_and_crushes_whoever_is_below() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD, RoleTypeId::Scientist]).await;
        l.world.server_set_effect(p[0], WHITE_CANDY, 1);
        run(&mut l, 0.1);
        l.world.server_set_effect(p[0], METAL, 1);
        run(&mut l, 0.1);
        assert_eq!(l.world.effect(p[0], WHITE_CANDY), 0);
        let at = l.server.identity(p[0]).unwrap().position;
        l.world.override_position(&mut l.server, p[1], at);
        l.world.deal_damage(&mut l.server, p[0], DamageHandler::universal(10., translations::POISONED));
        assert!((stat(&l, p[0], StatId::Health) - 98.).abs() < 1e-3);
        let fall = |damage| DamageHandler::universal(damage, translations::FALLDOWN);
        assert!(!l.world.deal_damage(&mut l.server, p[0], fall(30.)));
        l.world.deal_damage(&mut l.server, p[0], fall(100.));
        assert!((stat(&l, p[0], StatId::Health) - 93.).abs() < 1e-3);
        // 80 + 100 * 0.4 kills the scientist.
        assert_eq!(l.world.current_role(p[1]).unwrap().role, RoleTypeId::Spectator);
    }

    #[tokio::test]
    async fn spicy_burns_enemies_in_front_after_a_second() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD, RoleTypeId::Scientist]).await;
        let at = l.server.identity(p[0]).unwrap().position;
        l.world.override_position(&mut l.server, p[1], at);
        l.world.set_timed_effect(p[0], SPICY, 1, 10.);
        run(&mut l, 1.);
        assert_eq!(l.world.effect(p[1], BURNED), 0);
        run(&mut l, 0.4);
        assert_eq!(l.world.effect(p[1], BURNED), 1);
        assert!(stat(&l, p[1], StatId::Health) < 100.);
        assert!(l.world.has_block(p[0], crate::blockers::blocked::OPEN_INVENTORY));
    }

    #[tokio::test]
    async fn sugar_crave_burns_stamina_and_takes_its_ahp_back() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD]).await;
        l.world.server_set_effect(p[0], MARSHMALLOW, 1);
        l.world.server_set_effect(p[0], SUGAR_CRAVE, 1);
        run(&mut l, 1.);
        assert_eq!(stat(&l, p[0], StatId::Ahp), 450.);
        assert!((stat(&l, p[0], StatId::Stamina) - 14. / 15.).abs() < 0.01);
        run(&mut l, 14.2);
        assert_eq!(l.world.effect(p[0], SUGAR_CRAVE), 0);
        assert!(l.world.stats(p[0]).unwrap().ahp_processes().is_empty());
        assert_eq!(l.world.effect(p[0], MARSHMALLOW), u8::MAX);
    }

    #[tokio::test]
    async fn white_candy_grants_a_short_bypass_when_it_ends() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD]).await;
        l.world.server_set_effect(p[0], WHITE_CANDY, 1);
        run(&mut l, 0.1);
        assert!(l.world.has_block(p[0], crate::blockers::blocked::GRAB_ITEMS));
        l.world.server_set_effect(p[0], WHITE_CANDY, 0);
        run(&mut l, 0.1);
        assert_eq!(l.world.effect(p[0], TEMPORARY_BYPASS), 2);
        // A role change clears the effects without that aftermath.
        l.world.server_set_effect(p[0], WHITE_CANDY, 1);
        run(&mut l, 0.1);
        l.set_role(p[0], RoleTypeId::Scientist);
        run(&mut l, 0.1);
        assert_eq!(l.world.effect(p[0], TEMPORARY_BYPASS), 0);
    }

    #[tokio::test]
    async fn orange_candy_blinds_enemies_that_look_at_it() {
        let (mut l, p) = lobby(&[RoleTypeId::ClassD, RoleTypeId::Scientist]).await;
        let at = l.server.identity(p[1]).unwrap().position;
        let yaw = l.world.motor_yaw(p[1]).unwrap().to_radians();
        let step = |d: f32| [at[0] + yaw.sin() * d, at[1], at[2] + yaw.cos() * d];
        l.world.override_position(&mut l.server, p[0], step(-1.));
        l.world.server_set_effect(p[0], ORANGE_CANDY, 1);
        run(&mut l, 0.2);
        assert_eq!(l.world.effect(p[1], ORANGE_WITNESS), 0);
        l.world.override_position(&mut l.server, p[0], step(1.));
        run(&mut l, 0.2);
        assert_eq!((l.world.effect(p[1], ORANGE_WITNESS), l.world.effect(p[1], FLASHED)), (1, 1));
    }
}
