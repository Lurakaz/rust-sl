//! Item hooks of the SCP usables that are not consumables: SCP-330, SCP-244,
//! SCP-1576 and SCP-1344, plus the melee items. Each item module implements its part.
use super::{ItemType, World};
use sl_core::Server;

/// The usables whose StatusMessage requests are handled here.
pub(super) fn handles_status(kind: ItemType) -> bool {
    matches!(kind, ItemType::SCP1344 | ItemType::SCP1576 | ItemType::SCP244a | ItemType::SCP244b)
}

impl World {
    /// UsableItem.CanStartUsing and ServerValidateStartRequest overrides.
    pub(super) fn scp_item_can_start(&self, id: u32, serial: u16, kind: ItemType) -> bool {
        match kind {
            ItemType::SCP1344 => self.scp1344_can_start(id, serial),
            ItemType::SCP1576 => self.scp1576_can_start(serial),
            _ => true,
        }
    }
    /// UsableItem.OnUsingStarted overrides.
    pub(super) fn scp_item_started(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) {
        let _ = id;
        match kind {
            ItemType::SCP1344 => self.scp1344_started(srv, serial),
            ItemType::SCP1576 => self.scp1576_started(serial),
            _ => {}
        }
    }
    /// UsableItem.ServerValidateCancelRequest overrides; `using` is the
    /// serial of PlayerHandler.CurrentUsable.
    pub(super) fn scp_item_validate_cancel(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType, using: Option<u16>) -> bool {
        kind != ItemType::SCP1576 || self.scp1576_validate_cancel(srv, id, serial, using)
    }
    /// UsableItem.OnUsingCancelled overrides.
    pub(super) fn scp_item_cancelled(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) {
        let _ = (srv, id);
        if kind == ItemType::SCP1576 {
            self.scp1576_cancelled(serial);
        }
    }
    /// UsableItem.OnEquipped overrides.
    pub(super) fn scp_item_equipped(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) {
        let _ = id;
        match kind {
            ItemType::SCP330 => self.scp330_equipped(serial),
            ItemType::SCP1509 => self.scp1509_equipped(id, serial),
            ItemType::SCP1344 => self.scp1344_equipped(srv, serial),
            ItemType::MicroHID => self.micro_equipped(srv, serial),
            _ => {}
        }
    }
    /// ItemBase.AllowEquip overrides that depend on the instance.
    pub(super) fn scp_item_allow_equip(&self, serial: u16, kind: ItemType) -> bool {
        kind != ItemType::SCP1344 || self.scp1344_allow_equip(serial)
    }
    /// ItemBase.AllowHolster of these usables; `using` is UsableItem.IsUsing.
    pub(super) fn scp_item_allow_holster(&self, id: u32, serial: u16, using: bool) -> bool {
        let _ = id;
        if self.inventory.scp1576.items_contains(serial) {
            return true;
        }
        match self.scp1344_status(serial) {
            Some(_) => self.scp1344_allow_holster(serial),
            None => !using,
        }
    }
    /// ItemBase.OnHolstered overrides.
    pub(super) fn scp_item_holstered(&mut self, srv: &mut Server, id: u32, serial: u16, kind: Option<ItemType>) {
        match kind {
            Some(ItemType::Jailbird) => self.jailbird_holstered(srv, id, serial),
            Some(ItemType::SCP1509) => self.scp1509_holstered(srv, id, serial),
            Some(ItemType::MicroHID) => self.micro_holstered(srv, serial),
            Some(kind) if super::is_keycard(kind) => self.keycard_inspect(srv, serial, kind, false),
            _ => {}
        }
        self.scp1344_holstered(srv, serial);
        self.scp1576_holstered(srv, id, serial);
    }
    /// ItemBase.OnRemoved overrides, before the instance is destroyed.
    pub(super) fn scp_item_removed(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) {
        match kind {
            ItemType::SCP330 => self.scp330_removed(serial),
            ItemType::SCP1344 => self.scp1344_removed(srv, id, serial),
            ItemType::SCP1576 => self.scp1576_removed(serial),
            ItemType::SCP1509 => self.scp1509_removed(serial),
            ItemType::MarshmallowItem => self.inventory.marshmallows.remove(serial),
            ItemType::SCP1507Tape => self.tape_removed(serial),
            ItemType::MicroHID => self.micro_removed(srv, serial),
            ItemType::KeycardChaosInsurgency => self.inventory.cards.snakes.remove(serial),
            _ => {}
        }
    }
    /// UsableItem.ServerOnUsingCompleted overrides.
    pub(super) fn scp_item_completed(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) {
        match kind {
            ItemType::SCP330 => self.scp330_completed(srv, id, serial),
            ItemType::SCP1344 => self.scp1344_completed(srv, serial),
            ItemType::SCP1576 => self.scp1576_completed(id),
            ItemType::SCP244a | ItemType::SCP244b => {
                self.scp244_drop(srv, id, serial, kind, true);
            }
            _ => {}
        }
    }
    /// ItemBase.OnAdded.
    pub(super) fn scp_item_added(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType, picked_up: bool) {
        match kind {
            ItemType::Jailbird => self.jailbird_added(srv, serial, picked_up),
            ItemType::MicroHID => self.micro_added(srv, id, serial),
            ItemType::SCP1509 => self.scp1509_added(srv, id, serial),
            ItemType::MarshmallowItem => self.marshmallow_added(srv, id, serial),
            ItemType::SCP330 => self.scp330_added(srv, id, serial),
            ItemType::SCP1344 => self.scp1344_added(id, serial),
            ItemType::SCP1576 => self.scp1576_added(serial, None),
            _ => {}
        }
    }
    /// ItemBase.ServerDropItem overrides: Some(result) replaces the default drop.
    pub(super) fn scp_item_drop(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType) -> Option<Option<u32>> {
        match kind {
            ItemType::SCP1344 => self.scp1344_drop(srv, serial),
            ItemType::SurfaceAccessPass if self.single_use_card_destroyed(serial) => {
                self.server_remove_item(srv, id, serial);
                Some(None)
            }
            // MarshmallowItem.ServerDropItem only removes it.
            ItemType::MarshmallowItem => {
                self.server_remove_item(srv, id, serial);
                Some(None)
            }
            ItemType::SCP244a | ItemType::SCP244b => Some(self.scp244_drop(srv, id, serial, kind, false)),
            ItemType::ParticleDisruptor => self.disruptor_drop(srv, id, serial),
            _ => None,
        }
    }
    /// ItemBase.OnRemoved(pickup): the item state copied onto its pickup.
    pub(super) fn scp_item_dropped(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType, net: u32) {
        let _ = id;
        match kind {
            ItemType::Jailbird => self.jailbird_dropped(srv, serial, net),
            ItemType::MicroHID => self.micro_dropped(serial),
            ItemType::SCP1509 => self.scp1509_dropped(serial, net),
            ItemType::SCP330 => self.scp330_dropped(serial, net),
            ItemType::SCP1576 => self.scp1576_dropped(serial, net),
            ItemType::ParticleDisruptor => self.disruptor_dropped(srv, id, serial, net),
            ItemType::GunSCP127 => self.scp127_dropped(srv, id, serial),
            _ => {}
        }
    }
    /// InventoryExtensions.OnInventoryDropped subscribers.
    pub(super) fn scp_items_inventory_dropped(&mut self, srv: &mut Server, id: u32) {
        self.scp1344_inventory_dropped(srv, id);
    }
    /// PlayerStats.OnAnyPlayerDied subscribers.
    pub(crate) fn scp_items_player_died(&mut self, srv: &mut Server, id: u32) {
        self.scp1344_reset_owner(srv, id, true);
        self.hid_holder_died(srv, id);
    }
    pub(super) fn scp_pickup_spawned(&mut self, srv: &mut Server, net: u32, kind: ItemType) {
        let _ = srv;
        match kind {
            ItemType::SCP330 => self.scp330_pickup_spawned(net),
            ItemType::MicroHID => self.micro_pickup_spawned(net),
            ItemType::SCP244a | ItemType::SCP244b => self.scp244_pickup_spawned(net),
            _ => {}
        }
    }
    pub(super) fn scp_pickup_destroyed(&mut self, net: u32) {
        self.scp330_pickup_destroyed(net);
        self.scp244_pickup_destroyed(net);
        self.scp1509_pickup_destroyed(net);
        self.micro_pickup_destroyed(net);
    }
    /// ItemBase.EquipUpdate overrides of the held instance.
    pub(super) fn scp_item_equip_update(&mut self, srv: &mut Server, id: u32, serial: u16, kind: ItemType, dt: f32) {
        match kind {
            ItemType::SCP1576 => self.scp1576_equip_update(srv, id, serial, dt),
            ItemType::Jailbird => self.jailbird_equip_update(srv, id, serial, dt),
            ItemType::SCP1507Tape => self.tape_equip_update(srv, id, serial, dt),
            _ => {}
        }
    }
    pub(super) fn update_scp_items(&mut self, srv: &mut Server, dt: f32) {
        self.update_scp330(srv);
        self.update_scp1344(srv, dt);
        self.update_scp1576(srv);
        self.update_scp244(srv, dt);
        self.update_scp1509(srv, dt);
        self.update_marshmallows(srv, dt);
        self.update_micro_hids(srv, dt);
        self.update_flamingo_spawner(srv, dt);
    }
}
