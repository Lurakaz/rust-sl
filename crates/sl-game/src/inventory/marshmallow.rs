//! MarshmallowItem and the server side of MarshmallowEffect, granted by the
//! haunted blue and evil candies and SCP-021-J.
use super::{effects::index::*, firearms::autosync, AddReason, ItemType, World};
use crate::{
    damage::{DamageHandler, Kind},
    movement::Melee,
    stats::StatId,
    subroutines::{AbilityCooldown, TolerantAbilityCooldown},
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{NetworkReader, NetworkWriter};
use std::collections::HashMap;

/// _detectionRadius, _detectionOffset, _attackCooldown and _attackDamage.
const RADIUS: f32 = 0.91;
const OFFSET: f32 = 0.5;
const COOLDOWN: f64 = 0.7;
const DAMAGE: f32 = 90.;
const CACKLE_COOLDOWN: f64 = 7.;
/// MarshmallowEffect.TurnBackTime and the 3.5 s aftermath of EnableEffectConditionally.
const TURN_BACK: f32 = 1.1;
const AFTERMATH: f32 = 3.5;

/// MarshmallowItem.RpcType.
mod msg {
    pub const ATTACK_START: u8 = 0;
    pub const HIT: u8 = 1;
    pub const HOLSTER: u8 = 2;
    pub const EVIL: u8 = 3;
    pub const CACKLE: u8 = 4;
}

#[derive(Default)]
struct Instance {
    /// EvilMode with the kill code of EvilAHPProcess.
    evil: Option<i32>,
    attack: TolerantAbilityCooldown,
    cackle: AbilityCooldown,
}
#[derive(Default)]
pub(crate) struct Marshmallows(HashMap<u16, Instance>);
impl Marshmallows {
    pub(super) fn remove(&mut self, serial: u16) {
        self.0.remove(&serial);
    }
}

impl World {
    fn marshmallow_rpc(&self, srv: &mut Server, serial: u16, header: u8, data: &[u8]) {
        self.send_to_ready(srv, autosync(serial, ItemType::MarshmallowItem, header, data).as_slice());
    }
    /// The MarshmallowItem in the inventory.
    fn marshmallow(&self, id: u32) -> Option<u16> {
        let items = self.inventory(id)?.items.iter();
        items.filter(|(_, i)| i.kind == ItemType::MarshmallowItem).map(|(serial, _)| serial).next()
    }
    /// MarshmallowItem.EvilMode of the held instance.
    pub(crate) fn evil_marshmallow(&self, id: u32) -> bool {
        self.inventory.marshmallows.0.get(&self.held_serial(id)).is_some_and(|m| m.evil.is_some())
    }

    /// MarshmallowEffect.Enabled.
    pub(super) fn become_marshmallow(&mut self, srv: &mut Server, id: u32) {
        self.server_drop_everything(srv, id);
        self.server_add_item_reason(srv, id, ItemType::MarshmallowItem, AddReason::StatusEffect, 0);
        let state = self.holiday_state(id);
        state.turning_back = false;
        if let Some(code) = state.evil.take() {
            self.marshmallow_release(srv, id, code);
        }
    }
    /// MarshmallowEffect.Disabled.
    pub(super) fn leave_marshmallow(&mut self, srv: &mut Server, id: u32) {
        let held = self.held_serial(id);
        if !self.inventory.marshmallows.0.contains_key(&held) {
            return;
        }
        self.server_drop_item(srv, id, held);
        for index in [BLURRED, CONCUSSED, DEAFENED, EXHAUSTED, DISABLED] {
            self.set_timed_effect(id, index, 1, AFTERMATH);
        }
    }
    /// MarshmallowEffect.OnEffectUpdate and IntensityChanged.
    pub(super) fn turn_marshmallow_back(&mut self, srv: &mut Server, id: u32) {
        let left = self.get::<crate::state::PlayerEffectsController>(id, 2).map_or(0., |e| e.time_left(MARSHMALLOW));
        if left > 0. && left <= TURN_BACK {
            self.set_effect_intensity(id, MARSHMALLOW, u8::MAX);
        }
        let turning = self.effect(id, MARSHMALLOW) == u8::MAX;
        if std::mem::replace(&mut self.holiday_state(id).turning_back, turning) || !turning {
            return;
        }
        let held = self.held_serial(id);
        if self.inventory.marshmallows.0.contains_key(&held) {
            self.marshmallow_rpc(srv, held, msg::HOLSTER, &[]);
        }
    }

    /// The AHP of HauntedCandyEvil and Scp021J, whose process feeds the item.
    pub(super) fn release_evil(&mut self, srv: &mut Server, id: u32) {
        let stats = self.stats_mut(id);
        stats.kill_all_ahp();
        let code = stats.add_ahp_process(450., 450., 0., 1., 0., true);
        if self.marshmallow(id).is_some() {
            self.marshmallow_release(srv, id, code);
        } else {
            // The effect hands out the item at the next update.
            self.holiday_state(id).evil = Some(code);
        }
    }
    /// MarshmallowItem.ReleaseEvil.
    fn marshmallow_release(&mut self, srv: &mut Server, id: u32, code: i32) {
        let Some(serial) = self.marshmallow(id) else {
            return;
        };
        self.inventory.marshmallows.0.entry(serial).or_default().evil = Some(code);
        self.marshmallow_rpc(srv, serial, msg::EVIL, &[]);
    }

    /// MarshmallowItem.OnAdded.
    pub(super) fn marshmallow_added(&mut self, srv: &mut Server, id: u32, serial: u16) {
        self.inventory.marshmallows.0.insert(serial, Default::default());
        self.server_select_item(srv, id, serial);
    }

    /// MarshmallowItem.AlwaysUpdate.
    pub(super) fn update_marshmallows(&mut self, srv: &mut Server, dt: f32) {
        if self.inventory.marshmallows.0.is_empty() {
            return;
        }
        for id in self.hub_ids() {
            let Some(serial) = self.marshmallow(id) else {
                continue;
            };
            if self.inventory.marshmallows.0.get(&serial).is_some_and(|m| m.evil.is_some()) {
                self.stats_mut(id).heal(dt * 3.);
            }
            self.server_select_item(srv, id, serial);
        }
    }

    /// MarshmallowItem.ServerProcessCmd.
    pub(super) fn marshmallow_command(&mut self, srv: &mut Server, id: u32, serial: u16, payload: &[u8]) {
        let now = srv.local_time();
        let Some(item) = self.inventory.marshmallows.0.get_mut(&serial) else {
            return;
        };
        if payload.is_empty() {
            if item.evil.is_some() && item.cackle.is_ready(now) {
                item.cackle.trigger(now, CACKLE_COOLDOWN);
                let mut w = NetworkWriter::with_capacity(16);
                item.cackle.write(&mut w);
                self.marshmallow_rpc(srv, serial, msg::CACKLE, w.as_slice());
                self.cackle(srv, id);
            }
            return;
        }
        if !item.attack.tolerant_is_ready(now) {
            return;
        }
        item.attack.trigger(now, COOLDOWN);
        let mut reader = NetworkReader::new(payload);
        let attack = reader.read_u8().ok().and_then(|wp| self.read_melee(srv, id, &mut reader, wp, false));
        if let Some(attack) = attack {
            self.marshmallow_attack(srv, id, serial, &attack);
        }
        let swing = autosync(serial, ItemType::MarshmallowItem, msg::ATTACK_START, &[]);
        for (&other, session) in &self.sessions {
            if other != id {
                srv.send_bytes(session.conn, swing.as_slice(), sl_core::RELIABLE);
            }
        }
    }

    /// MarshmallowItem.ServerProcessCackle.
    fn cackle(&mut self, srv: &Server, id: u32) {
        let Some(from) = srv.identity(id).map(|i| Vector::from(i.position)).filter(|_| self.movement.active(id)) else {
            return;
        };
        for other in self.hub_ids() {
            let near = |i: &sl_core::Identity| (Vector::from(i.position) - from).norm() <= 5.;
            if self.movement.active(other) && srv.identity(other).is_some_and(near) && !self.evil_marshmallow(other) {
                let intensity = self.effect(other, TRAUMATIZED_BY_EVIL).max(1);
                self.set_timed_effect(other, TRAUMATIZED_BY_EVIL, intensity, 5.);
            }
        }
    }

    /// MarshmallowItem.ServerAttack: the player the client reported, or glass.
    fn marshmallow_attack(&mut self, srv: &mut Server, id: u32, serial: u16, attack: &Melee) {
        let Some(role) = self.current_role(id).map(|r| r.role) else {
            return;
        };
        let evil = self.evil_marshmallow(id);
        let target = attack.reported().filter(|&t| {
            let victim = self.current_role(t).map(|r| r.role);
            t != id
                && victim.is_some_and(|v| evil || self.role_damageable(role, v))
                && attack.score(self, srv, t, OFFSET, RADIUS).is_some()
        });
        let mut hit = false;
        if let Some(target) = target {
            let h = DamageHandler::new(Kind::Marshmallow, DAMAGE, self.footprint(id));
            hit = self.deal_damage(srv, target, h);
            if hit && !self.current_role(target).is_some_and(|r| r.role.is_alive()) {
                self.marshmallow_kill(srv, id, serial);
            }
        }
        if !hit {
            hit = attack.strike_window(self, id, OFFSET, RADIUS, DAMAGE);
        }
        if hit {
            self.sized_hitmarker(srv, id, 1., true);
            self.marshmallow_rpc(srv, serial, msg::HIT, &[]);
        }
    }

    /// SugarCrave.OnKill and the AHP an evil marshmallow gains.
    fn marshmallow_kill(&mut self, srv: &Server, id: u32, serial: u16) {
        let now = srv.local_time();
        if self.effect(id, SUGAR_CRAVE) != 0 {
            let stats = self.stats_mut(id);
            let stamina = (stats.cur(StatId::Stamina) + 7. / 15.).min(stats.max(StatId::Stamina));
            stats.set(StatId::Stamina, stamina, now);
        }
        let evil = self.inventory.marshmallows.0.get(&serial).and_then(|m| m.evil);
        if let Some(p) = evil.and_then(|code| self.stats_mut(id).ahp_process_mut(code)) {
            p.amount = (p.amount + 100.).min(p.limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId, test_support::Lobby, Holiday};

    async fn lobby() -> (Lobby, u32, u32) {
        let mut l = Lobby::new(2, Default::default()).await;
        l.world.holiday = Holiday::Halloween;
        let (a, b) = (l.players[0], l.players[1]);
        for (id, role) in [(a, RoleTypeId::ClassD), (b, RoleTypeId::ClassD)] {
            l.world.edit::<crate::state::PlayerEffectsController>(id, 2, 0).holiday = Holiday::Halloween;
            l.set_role(id, role);
        }
        run(&mut l, 0.1);
        (l, a, b)
    }
    fn run(l: &mut Lobby, seconds: f32) {
        for _ in 0..(seconds / 0.05).round() as usize {
            for id in l.players.clone() {
                l.world.edit::<crate::state::PlayerEffectsController>(id, 2, 1).tick_durations(0.05);
            }
            l.world.update_usables(&mut l.server, 0.05);
        }
    }

    #[tokio::test]
    async fn the_effect_trades_the_inventory_for_a_marshmallow() {
        let (mut l, a, _) = lobby().await;
        l.world.server_add_item(&mut l.server, a, ItemType::Medkit);
        l.world.server_set_effect(a, MARSHMALLOW, 1);
        run(&mut l, 0.1);
        let held = l.world.held_item(a).unwrap();
        assert_eq!(held.0, ItemType::MarshmallowItem);
        assert_eq!(l.world.inventory(a).unwrap().items.len(), 1);
        // It cannot be put away.
        l.world.server_select_item(&mut l.server, a, 0);
        assert_eq!(l.world.held_serial(a), held.1);
        l.world.set_timed_effect(a, MARSHMALLOW, 1, 2.);
        run(&mut l, 1.);
        assert_eq!(l.world.effect(a, MARSHMALLOW), u8::MAX);
        run(&mut l, 1.2);
        assert_eq!((l.world.effect(a, MARSHMALLOW), l.world.effect(a, CONCUSSED)), (0, 1));
        assert_eq!(l.world.inventory(a).unwrap().items.len(), 0);
    }

    #[tokio::test]
    async fn an_evil_marshmallow_kills_its_own_team_and_opens_scp_doors() {
        let (mut l, a, b) = lobby().await;
        l.world.server_set_effect(a, MARSHMALLOW, 1);
        l.world.release_evil(&mut l.server, a);
        run(&mut l, 0.1);
        assert!(l.world.evil_marshmallow(a) && !l.world.evil_marshmallow(b));
        let serial = l.world.held_serial(a);
        let code = l.world.inventory.marshmallows.0[&serial].evil.unwrap();
        l.world.stats_mut(a).ahp_process_mut(code).unwrap().amount = 200.;
        let at = l.server.identity(a).unwrap().position;
        let yaw = l.world.motor_yaw(a).unwrap().to_radians();
        let front = [at[0] + yaw.sin() * 0.6, at[1], at[2] + yaw.cos() * 0.6];
        l.world.override_position(&mut l.server, b, front);
        let (camera, rotation) = l.world.camera_pose(&l.server, a).unwrap();
        let mut attack = Melee::from_pose(camera, rotation);
        attack.claim(b, front.into());
        for alive in [true, false] {
            l.world.marshmallow_attack(&mut l.server, a, serial, &attack);
            assert_eq!(l.world.current_role(b).unwrap().role.is_alive(), alive);
        }
        assert_eq!(l.world.stats_mut(a).ahp_process_mut(code).unwrap().amount, 300.);
        // 90 damage at 0.75 is what the marshmallow itself takes from a friend.
        let hit = DamageHandler::new(Kind::Marshmallow, 40., l.world.footprint(b));
        l.world.stats_mut(a).kill_all_ahp();
        l.world.deal_damage(&mut l.server, a, hit);
        assert!((l.world.stats(a).unwrap().cur(StatId::Health) - 70.).abs() < 0.01);
    }

    #[tokio::test]
    async fn a_cackle_traumatizes_everyone_near_once_per_cooldown() {
        let (mut l, a, b) = lobby().await;
        l.world.server_set_effect(a, MARSHMALLOW, 1);
        run(&mut l, 0.1);
        let serial = l.world.held_serial(a);
        let at = l.server.identity(a).unwrap().position;
        l.world.override_position(&mut l.server, b, at);
        l.world.marshmallow_command(&mut l.server, a, serial, &[]);
        assert_eq!(l.world.effect(b, TRAUMATIZED_BY_EVIL), 0);
        l.world.release_evil(&mut l.server, a);
        l.world.marshmallow_command(&mut l.server, a, serial, &[]);
        assert_eq!(l.world.effect(b, TRAUMATIZED_BY_EVIL), 1);
        assert_eq!(l.world.effect(a, TRAUMATIZED_BY_EVIL), 0);
    }
}
