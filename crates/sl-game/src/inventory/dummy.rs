//! EquipUpdate of the items a dummy holds: the keys its actions press become
//! the commands a player's client sends.
use super::{jailbird, micro_hid, scp1509, ItemType, World};
use crate::{
    blockers::blocked::{ITEM_PRIMARY_ACTION, ITEM_USAGE},
    dummies::keys::{Key, Listener},
};
use sl_core::Server;
use sl_mirror::NetworkWriter;

/// Coin._lastUseSw.
const COIN_COOLDOWN: f64 = 0.6f32 as f64;
/// TapeItem.EquipTime.
const TAPE_EQUIP: f64 = 0.32f32 as f64;
/// _meleeDelay of the Jailbird and SCP-1509.
const MELEE_DELAY: f64 = 0.4f32 as f64;
/// Around the detection sphere of MeleeAutoSync.
const MELEE_RANGE_SQR: f32 = 9.;

/// An AutosyncItem of a dummy.
#[derive(Default)]
pub(crate) struct Emulated {
    pub input: Listener,
    pub gun: super::firearms::dummy::Emulation,
    /// When it was equipped.
    equipped: Option<f64>,
}

impl World {
    pub(crate) fn update_dummy_item(&mut self, srv: &mut Server, id: u32, serial: u16, item: &mut Emulated, dt: f32) {
        let Some(kind) = self.inventory(id).and_then(|i| i.items.get(serial)).map(|i| i.kind) else {
            return;
        };
        if self.held_serial(id) != serial {
            item.equipped = None;
            item.gun = Default::default();
            (item.input.started, item.input.delay, item.input.flag) = (None, 0., false);
            return;
        }
        let now = srv.local_time();
        let equipped = *item.equipped.get_or_insert(now);
        let a = &mut item.input;
        let primary = !self.has_block(id, ITEM_PRIMARY_ACTION);
        let usage = !self.has_block(id, ITEM_USAGE);
        match kind {
            ItemType::Coin if now >= a.ready_at && primary => {
                let keys = [Key::InspectItem, Key::Shoot, Key::Zoom];
                if keys.into_iter().any(|key| a.keys.down(key)) {
                    a.ready_at = now + COIN_COOLDOWN;
                    self.process_autosync(srv, id, serial, kind as u8, &[]);
                }
            }
            ItemType::SCP1507Tape if now - equipped >= TAPE_EQUIP && primary => {
                if a.keys.down(Key::Shoot) {
                    self.process_autosync(srv, id, serial, kind as u8, &[]);
                }
            }
            ItemType::MicroHID => {
                let input = (u8::from(a.keys.held(Key::Shoot)) * micro_hid::INPUT_PRIMARY)
                    | (u8::from(a.keys.held(Key::Zoom)) * micro_hid::INPUT_SECONDARY);
                let inspect = a.keys.down(Key::InspectItem);
                // InputSyncModule._lastSent.
                if a.line.unwrap_or(0) != usize::from(input) {
                    a.line = Some(input.into());
                    self.process_autosync(srv, id, serial, kind as u8, &[micro_hid::module::INPUT, input]);
                }
                if inspect {
                    self.process_autosync(srv, id, serial, kind as u8, &[micro_hid::module::INSPECTOR]);
                }
            }
            ItemType::Jailbird => {
                use jailbird::msg::*;
                if self.jailbird_charging(serial) || self.dummy_swing(srv, id, serial, kind, a, ATTACK_PERFORMED) || now < a.ready_at {
                    return;
                }
                let send = |w: &mut Self, srv: &mut Server, header| w.process_autosync(srv, id, serial, kind as u8, &[header]);
                // `delay` holds the start of _chargeLoadStopwatch relative to `equipped`.
                let load = |a: &Listener| now - equipped - f64::from(a.delay);
                if a.keys.held(Key::Zoom) && primary {
                    if !a.flag {
                        (a.flag, a.delay) = (true, (now - equipped) as f32);
                        send(self, srv, CHARGE_LOAD_TRIGGERED);
                    }
                    if load(a) < jailbird::CHARGE_AUTOENGAGE {
                        return;
                    }
                }
                if std::mem::take(&mut a.flag) {
                    let ready = load(a) > jailbird::CHARGE_READY && primary;
                    send(self, srv, if ready { CHARGE_STARTED } else { CHARGE_FAILED });
                }
                if a.keys.down(Key::InspectItem) && usage {
                    send(self, srv, INSPECT);
                }
                if a.keys.held(Key::Shoot) && primary {
                    a.started = Some(now);
                    a.ready_at = now + jailbird::MELEE_COOLDOWN;
                    send(self, srv, ATTACK_TRIGGERED);
                }
            }
            ItemType::SCP1509 => {
                use scp1509::msg::*;
                if self.dummy_swing(srv, id, serial, kind, a, ATTACK_PERFORMED) || now < a.ready_at {
                    return;
                }
                if a.keys.down(Key::InspectItem) && usage {
                    self.process_autosync(srv, id, serial, kind as u8, &[INSPECT]);
                }
                if a.keys.held(Key::Shoot) && primary {
                    a.started = Some(now);
                    a.ready_at = now + scp1509::MELEE_COOLDOWN;
                    self.process_autosync(srv, id, serial, kind as u8, &[ATTACK_TRIGGERED]);
                }
            }
            _ if super::template(kind).is_some_and(|t| t.firearm.is_some()) => {
                self.update_dummy_firearm(srv, id, serial, item, dt);
            }
            // KeycardItem only inspects with an idle viewmodel.
            _ if super::template(kind).is_some_and(|t| t.cls == "KeycardItem") => {
                a.keys.down(Key::InspectItem);
            }
            _ => {}
        }
    }

    /// The pending MeleeAutoSync.ClientTryAttack; true while an attack is triggered.
    fn dummy_swing(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType, a: &mut Listener, header: u8) -> bool {
        let Some(start) = a.started else {
            return false;
        };
        if srv.local_time() - start < MELEE_DELAY {
            return true;
        }
        a.started = None;
        if let (Some((_, q)), Some(at)) = (self.camera_pose(srv, id), srv.identity(id).map(|i| i.position)) {
            let mut w = NetworkWriter::new();
            w.write_u8(header);
            self.write_relative_position(&mut w, at);
            for v in [q.i, q.j, q.k, q.w] {
                w.write_f32(v);
            }
            let targets = self.dummy_enemies(srv, id, MELEE_RANGE_SQR);
            w.write_u8(targets.len() as u8);
            for (hub, position) in targets {
                crate::movement::write_hub(self, &mut w, Some(hub));
                self.write_relative_position(&mut w, position.into());
            }
            self.process_autosync(srv, id, serial, kind as u8, w.as_slice());
        }
        true
    }

    /// ItemBase.AllowDropping of an inventory instance.
    pub(crate) fn item_allow_dropping(&self, id: u32, serial: u16, item: super::Stored) -> bool {
        matches!(item.kind, ItemType::ParticleDisruptor | ItemType::MicroHID)
            || self.item_allow_holster(id, serial, item)
            || self.held_serial(id) != serial
    }
    /// ItemBase.AllowEquip of an inventory instance.
    pub(crate) fn item_allow_equip(&self, serial: u16, item: super::Stored) -> bool {
        super::allow_equip(item) && self.scp_item_allow_equip(serial, item.kind)
    }
    pub(crate) fn dummy_candies(&self, serial: u16) -> Vec<u8> {
        self.bag_candies(serial).to_vec()
    }
    pub(crate) fn is_usable(kind: ItemType) -> bool {
        super::usables::usable(kind).is_some()
    }
}
