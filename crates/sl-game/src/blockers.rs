//! InteractionCoordinator: the IInteractionBlocker set of a hub, derived from
//! its status effects, role and held item instead of being registered.
use crate::{inventory::ItemType, roles::RoleTypeId as Role, MovementEffect, World};

/// Interactables.BlockedInteraction flags.
pub(crate) mod blocked {
    pub const GENERAL: u16 = 1;
    pub const OPEN_INVENTORY: u16 = 2;
    pub const BE_DISARMED: u16 = 4;
    pub const GRAB_ITEMS: u16 = 8;
    pub const ITEM_PRIMARY_ACTION: u16 = 0x10;
    pub const ITEM_USAGE: u16 = 0x30;
    pub const UNDISARM_PLAYERS: u16 = 0x40;
    pub const ITEM_CONSUMPTION: u16 = 0x80;
    pub const ALL: u16 = 0xFFFF;
}
use blocked::*;

impl World {
    /// InteractionCoordinator.AnyBlocker: one blocker must hold every flag.
    pub(crate) fn has_block(&self, id: u32, flags: u16) -> bool {
        let blocks = |b: u16| b & flags == flags;
        if let Some(e) = self.get::<crate::state::PlayerEffectsController>(id, 2) {
            // SeveredHands, Grappled and Rappelling block everything.
            let on = |index: usize| e.values.get(index).is_some_and(|&v| v != 0);
            if on(26) || on(57) || on(60) {
                return blocks(ALL);
            }
            // Scp956Target.
            if self.frozen_by_pinata(id) {
                return blocks(ALL);
            }
            // Spicy and WhiteCandy.
            if (on(67) && blocks(OPEN_INVENTORY)) || (on(75) && blocks(GRAB_ITEMS)) {
                return true;
            }
            if on(MovementEffect::Strangled as usize) && blocks(ITEM_USAGE | OPEN_INVENTORY) {
                return true;
            }
        }
        let Some(role) = self.current_role(id) else {
            return false;
        };
        let by_role = match role.role {
            // Scp106StalkAbility.
            Role::Scp106 if self.motor_stalking(id) => ALL,
            // Scp3114Inventory.
            Role::Scp3114 if role.disguise.is_some() => ITEM_PRIMARY_ACTION,
            Role::Scp3114 => OPEN_INVENTORY | GRAB_ITEMS,
            // Scp953InventoryAbility: Scp953RoleDisguise.InventoryEnabled.
            Role::Scp953 if role.disguise.is_some_and(|r| r.is_human()) => ITEM_CONSUMPTION,
            Role::Scp953 => ITEM_CONSUMPTION | OPEN_INVENTORY | GRAB_ITEMS,
            _ => 0,
        };
        if by_role != 0 && blocks(by_role) {
            return true;
        }
        // MarshmallowItem registers itself while it exists in the inventory.
        blocks(OPEN_INVENTORY | BE_DISARMED | GRAB_ITEMS)
            && self
                .inventory(id)
                .is_some_and(|i| i.items.iter().any(|(_, item)| item.kind == ItemType::MarshmallowItem))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[tokio::test]
    async fn a_single_blocker_must_hold_every_flag() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::ClassD);
        l.world.server_set_effect(a, 35, 0);
        assert!(!l.world.has_block(a, GENERAL));
        l.world.server_set_effect(a, 38, 1);
        assert!(l.world.has_block(a, ITEM_PRIMARY_ACTION) && l.world.has_block(a, ITEM_USAGE));
        assert!(!l.world.has_block(a, GENERAL) && !l.world.has_block(a, GRAB_ITEMS));
        l.world.server_set_effect(a, 38, 0);
        l.world.server_set_effect(a, 57, 1);
        assert!(l.world.has_block(a, GENERAL) && l.world.has_block(a, ITEM_CONSUMPTION));
        l.world.server_set_effect(a, 57, 0);
        l.set_role(a, Role::Scp3114);
        assert!(l.world.has_block(a, GRAB_ITEMS) && !l.world.has_block(a, ITEM_PRIMARY_ACTION));
    }
}
