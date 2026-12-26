//! JailbirdItem and JailbirdDeteriorationTracker: melee, charge, wear states
//! and the explosion of a broken charge.
use crate::HashMap;
use crate::movement::bodies::Cue;
use super::{firearms::autosync, melee::HitResult, pickups::Extra, ItemType, World};
use crate::{
    blockers::blocked::{ITEM_PRIMARY_ACTION, ITEM_USAGE},
    damage::{DamageHandler, Kind},
    subroutines::TolerantAbilityCooldown,
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::NetworkReader;

/// JailbirdMessageType.
pub(crate) mod msg {
    pub const UPDATE_STATE: u8 = 0;
    pub const BROKEN: u8 = 1;
    pub const HOLSTERED: u8 = 2;
    pub const ATTACK_TRIGGERED: u8 = 3;
    pub const ATTACK_PERFORMED: u8 = 4;
    pub const CHARGE_LOAD_TRIGGERED: u8 = 5;
    pub const CHARGE_FAILED: u8 = 6;
    pub const CHARGE_STARTED: u8 = 7;
    pub const INSPECT: u8 = 8;
}

/// JailbirdItem prefab values.
const MELEE_DAMAGE: f32 = 50.;
const CHARGE_DAMAGE: f32 = 200.;
pub(super) const MELEE_COOLDOWN: f64 = 0.7;
const CHARGE_DURATION: f64 = 1.2;
pub(super) const CHARGE_AUTOENGAGE: f64 = 5.;
/// _chargeReadyTime.
pub(super) const CHARGE_READY: f64 = 2.3f32 as f64;
const BROKEN_REMOVE_TIME: f32 = 4.;
const CONCUSSION: f32 = 3.;
const FLASHED: f32 = 1.;
pub(super) const CHARGE_SPEED: f32 = 100.;
pub(super) const CHARGE_LIMIT: f32 = 17.;
/// JailbirdItem.ServerChargeTolerance.
const TOLERANCE: f64 = 0.4;
/// ExplosionType.Jailbird.
const EXPLOSION: u8 = 5;
/// JailbirdWearState.Broken.
const BROKEN: u8 = 5;
const ALMOST_BROKEN: u8 = 4;
/// JailbirdDeteriorationTracker._damageToWearState: stepped keys, one per state.
const DAMAGE_STATES: [f32; 6] = [0., 300., 500., 700., 900., 1000.];
/// Scp914CoarseDamage: the first damage key whose value is AlmostBroken. The
/// charge curve has no such key, so Scp914CoarseCharges stays 0.
const COARSE_DAMAGE: f32 = 900.;

/// Totals live per serial, as C# hands them between item and pickup.
#[derive(Clone, Copy)]
pub(super) struct Jailbird {
    charges: i32,
    damage: f32,
    wear: u8,
    remove: f32,
    charging: bool,
    reset: f64,
    /// _chargeLoadStopwatch start.
    load: Option<f64>,
    triggered: bool,
    play_audio: bool,
    cooldown: TolerantAbilityCooldown,
}
impl Default for Jailbird {
    fn default() -> Self {
        Self {
            charges: 0,
            damage: 0.,
            wear: 0,
            remove: BROKEN_REMOVE_TIME,
            charging: false,
            reset: 0.,
            load: None,
            triggered: false,
            play_audio: false,
            cooldown: Default::default(),
        }
    }
}
impl Jailbird {
    /// The higher state of both deterioration curves.
    fn state(&self) -> u8 {
        let damage = DAMAGE_STATES.iter().rposition(|&d| self.damage >= d).unwrap_or(0) as u8;
        // _chargesToWearState: linear from (0, 0) to (5, 5.1).
        let charges = (self.charges as f32 * 1.02).clamp(0., 5.) as u8;
        damage.max(charges)
    }
}

pub(super) type Jailbirds = HashMap<u16, Jailbird>;

impl World {
    fn jailbird_rpc(&self, srv: &mut Server, serial: u16, header: u8, data: &[u8]) {
        self.animation_cue(Cue::Jailbird(serial, header));
        self.send_to_ready(srv, autosync(serial, ItemType::Jailbird, header, data).as_slice());
    }

    /// JailbirdDeteriorationTracker.RecheckUsage.
    fn jailbird_recheck(&mut self, srv: &mut Server, serial: u16) {
        let Some(j) = self.inventory.jailbirds.get_mut(&serial) else {
            return;
        };
        j.wear = j.state();
        let wear = j.wear;
        self.jailbird_rpc(srv, serial, msg::UPDATE_STATE, &[wear]);
        if wear == BROKEN {
            self.jailbird_rpc(srv, serial, msg::BROKEN, &[]);
        }
    }

    /// JailbirdItem.OnAdded; a pickup outside a locker skips the recheck.
    pub(super) fn jailbird_added(&mut self, srv: &mut Server, serial: u16, from_pickup: bool) {
        let old = self.inventory.jailbirds.get(&serial).copied().unwrap_or_default();
        let new = Jailbird { charges: old.charges, damage: old.damage, wear: old.wear, ..Default::default() };
        self.inventory.jailbirds.insert(serial, new);
        if !from_pickup {
            self.jailbird_recheck(srv, serial);
        }
    }

    /// JailbirdItem.OnAdded: a pickup still inside its locker is equipped.
    pub(super) fn jailbird_from_locker(&mut self, srv: &mut Server, id: u32, serial: u16) {
        self.server_select_item(srv, id, serial);
        self.jailbird_recheck(srv, serial);
    }

    /// JailbirdItem.OnRemoved(pickup).
    pub(super) fn jailbird_dropped(&mut self, srv: &mut Server, serial: u16, net: u32) {
        let wear = self.inventory.jailbirds.get(&serial).map_or(0, |j| j.wear);
        if wear == BROKEN {
            self.destroy_pickup(srv, net);
        } else {
            self.set_pickup_extra(net, Extra::Jailbird(wear));
        }
    }

    /// JailbirdItem.AllowHolster.
    pub(super) fn jailbird_allow_holster(&self, serial: u16) -> bool {
        self.inventory.jailbirds.get(&serial).is_none_or(|j| !j.charging && j.load.is_none())
    }

    pub(crate) fn jailbird_charging(&self, serial: u16) -> bool {
        self.inventory.jailbirds.get(&serial).is_some_and(|j| j.charging)
    }

    /// JailbirdItem.OnHolstered.
    pub(super) fn jailbird_holstered(&mut self, srv: &mut Server, id: u32, serial: u16) {
        let Some(j) = self.inventory.jailbirds.get_mut(&serial) else {
            return;
        };
        j.load = None;
        j.charging = false;
        j.triggered = false;
        let broken = j.wear == BROKEN;
        self.jailbird_rpc(srv, serial, msg::HOLSTERED, &[]);
        // Still in the inventory: !IsBeingRemoved.
        if broken && self.inventory(id).is_some_and(|i| i.items.get(serial).is_some()) {
            self.server_remove_item(srv, id, serial);
        }
    }

    /// JailbirdItem.EquipUpdate.
    pub(super) fn jailbird_equip_update(&mut self, srv: &mut Server, id: u32, serial: u16, dt: f32) {
        let now = srv.local_time();
        let Some(j) = self.inventory.jailbirds.get_mut(&serial) else {
            return;
        };
        if j.wear == BROKEN {
            j.remove -= dt;
            if j.remove < 0. {
                self.server_remove_item(srv, id, serial);
            }
        } else if j.charging && j.reset - now < -TOLERANCE {
            self.jailbird_attack(srv, id, serial, None);
        }
    }

    /// JailbirdPickup.ServerOnUpgraded. Inventory upgrades also go through a pickup.
    pub(crate) fn jailbird_upgraded(&mut self, net: u32, coarse: bool) {
        let Some(serial) = self.pickup(net).map(|p| p.info.serial) else {
            return;
        };
        let (damage, wear) = if coarse { (COARSE_DAMAGE, ALMOST_BROKEN) } else { (0., 0) };
        let j = self.inventory.jailbirds.entry(serial).or_default();
        (j.charges, j.damage, j.wear) = (0, damage, wear);
        self.set_pickup_extra(net, Extra::Jailbird(wear));
    }

    /// JailbirdItem.ServerProcessCmd.
    pub(super) fn jailbird_command(&mut self, srv: &mut Server, id: u32, serial: u16, payload: &[u8]) {
        let now = srv.local_time();
        let mut reader = NetworkReader::new(payload);
        let Ok(header) = reader.read_u8() else {
            return;
        };
        // allowInspect gates every message.
        if self.held_serial(id) != serial || self.has_block(id, ITEM_USAGE) {
            return;
        }
        let allow_attack = !self.has_block(id, ITEM_PRIMARY_ACTION);
        let Some(j) = self.inventory.jailbirds.get_mut(&serial).filter(|j| j.wear != BROKEN) else {
            return;
        };
        match header {
            msg::ATTACK_TRIGGERED => {
                if !allow_attack || j.triggered || j.load.is_some() || !j.cooldown.tolerant_is_ready(now) {
                    return;
                }
                j.triggered = true;
                j.cooldown.trigger(now, MELEE_COOLDOWN);
                self.jailbird_rpc(srv, serial, header, &[]);
            }
            msg::ATTACK_PERFORMED if allow_attack => {
                if !j.charging && !std::mem::take(&mut j.triggered) {
                    return;
                }
                self.jailbird_attack(srv, id, serial, Some(&mut reader));
            }
            msg::INSPECT => {
                if self.may_inspect(srv, id, serial) {
                    self.jailbird_rpc(srv, serial, header, &[]);
                }
            }
            msg::CHARGE_FAILED => {
                j.load = None;
                self.jailbird_rpc(srv, serial, header, &[]);
            }
            msg::CHARGE_LOAD_TRIGGERED => {
                if !allow_attack || j.charging || j.load.is_some() {
                    return;
                }
                j.load = Some(now);
                self.jailbird_rpc(srv, serial, header, &[]);
            }
            msg::CHARGE_STARTED => {
                let loaded = j.load.map_or(0., |t| now - t);
                if !allow_attack || loaded - TOLERANCE > CHARGE_AUTOENGAGE || loaded + TOLERANCE < CHARGE_DURATION {
                    self.jailbird_rpc(srv, serial, msg::CHARGE_FAILED, &[]);
                    return;
                }
                if j.charging {
                    return;
                }
                j.load = None;
                j.charging = true;
                j.reset = now + CHARGE_DURATION;
                j.charges += 1;
                let reset = j.reset.to_le_bytes();
                self.jailbird_rpc(srv, serial, header, &reset);
            }
            _ => {}
        }
    }

    /// JailbirdItem.JailbirdServerAttack and ApplyDamage.
    fn jailbird_attack(&mut self, srv: &mut Server, id: u32, serial: u16, reader: Option<&mut NetworkReader<'_>>) {
        let charging = self.jailbird_charging(serial);
        let damage = if charging { CHARGE_DAMAGE } else { MELEE_DAMAGE };
        let attacker = self.footprint(id);
        let swing = self.melee_attack(srv, id, reader, |direction, _| {
            DamageHandler::new(Kind::Jailbird { direction }, damage, attacker.clone())
        });
        if charging {
            for &target in &swing.damaged {
                self.add_effect_duration(target, super::effects::index::FLASHED, 1, FLASHED);
                self.add_effect_duration(target, super::effects::index::CONCUSSED, 1, CONCUSSION);
            }
        }
        let any = swing.result == HitResult::HitPlayer;
        let Some(j) = self.inventory.jailbirds.get_mut(&serial) else {
            return;
        };
        if !charging {
            j.damage += damage * (swing.damaged.len() + swing.windows) as f32;
        }
        j.play_audio = swing.play_audio.unwrap_or(j.play_audio);
        let audio = j.play_audio;
        self.jailbird_rpc(srv, serial, msg::ATTACK_PERFORMED, &[any.into(), audio.into()]);
        self.jailbird_recheck(srv, serial);
        if charging {
            let broken = self.inventory.jailbirds.get_mut(&serial).is_some_and(|j| {
                j.charging = false;
                j.wear == BROKEN
            });
            if broken && any {
                if let Some(position) = srv.identity(id).map(|i| Vector::from(i.position)) {
                    self.server_explode(srv, position, &attacker, EXPLOSION);
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{inventory::AUTOSYNC, roles::RoleTypeId, stats::StatId, test_support::Lobby};

    async fn duel() -> (Lobby, u32, u32, u16) {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, RoleTypeId::ClassD);
        l.set_role(b, RoleTypeId::NtfCaptain);
        for id in [a, b] {
            l.world.server_set_effect(id, crate::damage::SPAWN_PROTECTED, 0);
        }
        let serial = l.world.server_add_item(&mut l.server, a, ItemType::Jailbird).unwrap();
        l.world.server_select_item(&mut l.server, a, serial);
        face(&mut l, a, b);
        l.drain();
        (l, a, b, serial)
    }
    /// Puts b one meter in front of a.
    pub(crate) fn face(l: &mut Lobby, a: u32, b: u32) {
        let (_, rotation) = l.world.camera_pose(&l.server, a).unwrap();
        let mut at = Vector::from(l.server.identity(a).unwrap().position);
        let mut forward = rotation * Vector::z();
        forward.y = 0.;
        at += forward.normalize();
        l.server.identity_mut(b).unwrap().position = at.into();
    }
    /// AttackPerformed claiming both current positions.
    pub(crate) fn swing(l: &Lobby, header: u8, a: u32, b: u32) -> Vec<u8> {
        let mut w = sl_mirror::NetworkWriter::new();
        w.write_u8(header);
        let layout = &l.world.layout;
        let at = |id: u32| layout.relative(l.server.identity(id).unwrap().position, 0.).unwrap();
        at(a).write_position(&mut w);
        let (_, r) = l.world.camera_pose(&l.server, a).unwrap();
        for c in [r.i, r.j, r.k, r.w] {
            w.write_f32(c);
        }
        w.write_u8(1);
        w.write_u8(l.world.player_id(b).unwrap() as u8);
        at(b).write_position(&mut w);
        w.as_slice().to_vec()
    }

    #[test]
    fn wear_follows_the_higher_curve() {
        let state = |charges, damage| Jailbird { charges, damage, ..Default::default() }.state();
        assert_eq!([state(0, 0.), state(0, 299.), state(0, 300.), state(0, 950.)], [0, 0, 1, 4]);
        assert_eq!([state(1, 0.), state(4, 0.), state(5, 0.), state(9, 0.), state(2, 1000.)], [1, 4, 5, 5, 5]);
    }

    #[tokio::test]
    async fn swings_break_glass_and_count_as_a_hit() {
        let (mut l, a, _, serial) = duel().await;
        l.world.generate_layout(&mut l.server, 1);
        let (window, from, dir) = l.world.exposed_window();
        l.look_along(a, from, dir);
        l.drain();
        l.world.jailbird_attack(&mut l.server, a, serial, None);
        assert!(l.world.window_health(window) <= 0.);
        assert_eq!(l.world.inventory.jailbirds[&serial].damage % MELEE_DAMAGE, 0.);
        assert!(l.world.inventory.jailbirds[&serial].damage > 0.);
        assert!(!l.outgoing(a, "Hitmarker+HitmarkerMessage").is_empty());
    }

    #[tokio::test]
    async fn triggered_attack_damages_and_wears_down() {
        let (mut l, a, b, serial) = duel().await;
        let hit = swing(&l, msg::ATTACK_PERFORMED, a, b);
        let before = l.world.stats(b).unwrap().cur(StatId::Health);
        // An attack without the trigger is ignored.
        l.world.process_autosync(&mut l.server, a, serial, ItemType::Jailbird as u8, &hit);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), before);
        l.world.process_autosync(&mut l.server, a, serial, ItemType::Jailbird as u8, &[msg::ATTACK_TRIGGERED]);
        l.world.process_autosync(&mut l.server, a, serial, ItemType::Jailbird as u8, &hit);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), before - 50.);
        let j = l.world.inventory.jailbirds[&serial];
        assert_eq!((j.damage, j.wear), (50., 0));
        let sent = l.outgoing(b, AUTOSYNC);
        let payloads: Vec<_> = sent.iter().map(|m| m[6..].to_vec()).collect();
        assert_eq!(payloads, [vec![3], vec![4, 1, 1], vec![0, 0]]);
    }

    #[tokio::test]
    async fn charge_needs_loading_and_a_broken_jailbird_disappears() {
        let (mut l, a, b, serial) = duel().await;
        let kind = ItemType::Jailbird as u8;
        l.world.process_autosync(&mut l.server, a, serial, kind, &[msg::CHARGE_STARTED]);
        assert_eq!(l.outgoing(a, AUTOSYNC)[0][6..], [msg::CHARGE_FAILED]);
        l.world.process_autosync(&mut l.server, a, serial, kind, &[msg::CHARGE_LOAD_TRIGGERED]);
        assert!(!l.world.jailbird_allow_holster(serial));
        let j = l.world.inventory.jailbirds.get_mut(&serial).unwrap();
        *j.load.as_mut().unwrap() -= 2.3;
        j.charges = 4;
        l.world.process_autosync(&mut l.server, a, serial, kind, &[msg::CHARGE_STARTED]);
        assert!(l.world.jailbird_charging(serial));
        l.world.update_inventories(&mut l.server, &[a]);
        let inv = l.world.get::<crate::state::Inventory>(a, 19).unwrap();
        assert_eq!((inv.limit, inv.movement), (17., 100.));
        // The server attacks by itself 0.4 s after the reset time.
        l.world.inventory.jailbirds.get_mut(&serial).unwrap().reset -= 2.;
        l.world.jailbird_equip_update(&mut l.server, a, serial, 0.);
        assert!(l.world.is_dead(b));
        assert_eq!(l.world.inventory.jailbirds[&serial].wear, BROKEN);
        if l.world.held_serial(a) == serial {
            l.world.jailbird_equip_update(&mut l.server, a, serial, 4.1);
        }
        assert!(l.world.inventory(a).unwrap().items.get(serial).is_none());
    }
}
