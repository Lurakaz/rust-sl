//! DoorPermissionsPolicy.CheckPermissions(ReferenceHub), GetCombinedPermissions
//! and the IDoorPermissionProvider roles and keycards.
use crate::{
    inventory::{ItemType, INVENTORY},
    roles::{RoleTypeId as Role, Team},
    state::Inventory,
    World,
};
use serde::Deserialize;
use sl_core::Server;
use sl_mirror::{message_id, NetworkWriter};
use std::{collections::HashMap, sync::OnceLock};

/// DoorPermissionFlags.
pub(crate) mod flags {
    pub const CHECKPOINTS: u16 = 1;
    pub const EXIT_GATES: u16 = 2;
    pub const INTERCOM: u16 = 4;
    pub const ALPHA_WARHEAD: u16 = 8;
    pub const CONTAINMENT_1: u16 = 0x10;
    pub const ARMORY_1: u16 = 0x80;
    pub const SCP_OVERRIDE: u16 = 0x400;
    pub const ALL: u16 = 0x7ff;
}

/// KeycardLevels.Permissions with clamped levels.
pub(crate) fn keycard_levels(containment: i32, armory: i32, admin: i32) -> u16 {
    const ADMIN: [u16; 4] = [
        0,
        flags::CHECKPOINTS | flags::INTERCOM,
        flags::EXIT_GATES,
        flags::ALPHA_WARHEAD,
    ];
    let mut result = 0;
    for i in 0..containment.clamp(0, 3) {
        result |= flags::CONTAINMENT_1 << i;
    }
    for i in 0..armory.clamp(0, 3) {
        result |= flags::ARMORY_1 << i;
    }
    for level in ADMIN.iter().skip(1).take(admin.clamp(0, 3) as usize) {
        result |= level;
    }
    result
}

#[derive(Deserialize)]
struct ItemPermissions {
    /// PredefinedPermsDetail containment, armory and admin levels.
    keycard: Option<[i32; 3]>,
    /// SingleUseKeycardItem _singleUsePermissions, _allowClosingDoors.
    single_use: Option<(u16, u8)>,
}
fn items() -> &'static HashMap<i32, ItemPermissions> {
    static DATA: OnceLock<HashMap<i32, ItemPermissions>> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../../data/items.json")).unwrap()
    })
}

/// The held item as a provider: ItemType and serial (PermissionsUsedCallback).
type Callback = Option<(ItemType, u16)>;

impl World {
    pub(crate) fn held_item(&self, player: u32) -> Option<(ItemType, u16)> {
        let item = &self.get::<Inventory>(player, INVENTORY as usize)?.item;
        (item.1 != 0).then_some(())?;
        Some((ItemType::from_i32(item.0)?, item.1))
    }
    /// IDoorPermissionProvider.GetPermissions of CurInstance.
    fn item_permissions(&self, player: u32, door: usize) -> Option<(u16, ItemType, u16)> {
        let (kind, serial) = self.held_item(player)?;
        let data = items().get(&(kind as i32))?;
        let policy = self.doors.list[door].policy;
        let perms = if let Some((single, allow_closing)) = data.single_use {
            let destroyed = self.single_use_card_destroyed(serial);
            if destroyed || (allow_closing == 0 && self.doors.list[door].vars.target) || !policy.check(single) {
                0
            } else {
                single
            }
        } else if let Some([c, a, admin]) = data.keycard {
            keycard_levels(c, a, admin)
        } else if data_is_custom_keycard(kind) {
            self.custom_permissions(serial)
        } else {
            return None;
        };
        Some((perms, kind, serial))
    }
    /// The current role as an IDoorPermissionProvider.
    fn role_permissions(&self, player: u32, door: usize) -> Option<u16> {
        let role = self.current_role(player)?.role;
        // FpcStandardScp, which every Scp1507Role variant derives from.
        if role == Role::Scp079 {
            return Some(u16::MAX);
        }
        if role.team() != Team::Scps && !crate::movement::visibility::flamingo(role) {
            return None;
        }
        match role {
            Role::Scp3114 if self.current_role(player)?.disguise.is_some() => self
                .item_permissions(player, door)
                .map(|p| p.0)
                .or(Some(flags::SCP_OVERRIDE)),
            Role::Scp953 => {
                let policy = self.doors.list[door].policy;
                match self.item_permissions(player, door) {
                    Some((perms, ..)) if policy.required == 0 || policy.check(perms) => Some(0),
                    _ => Some(flags::SCP_OVERRIDE),
                }
            }
            _ => Some(flags::SCP_OVERRIDE),
        }
    }

    /// TemporaryBypass.GetPermissions, and those of an evil MarshmallowItem.
    fn bypass_effect(&self, player: u32) -> Option<u16> {
        let evil = self.evil_marshmallow(player);
        match self.effect(player, crate::inventory::effects::index::TEMPORARY_BYPASS) {
            0 => evil.then_some(flags::SCP_OVERRIDE),
            1 => Some(flags::SCP_OVERRIDE),
            _ => Some(flags::ALL),
        }
    }

    /// DoorPermissionsPolicy.CheckPermissions(hub, requester, out callback).
    pub(super) fn door_permissions(&self, player: u32, door: usize) -> (bool, Callback) {
        let policy = self.doors.list[door].policy;
        if policy.required == 0 || self.doors.bypass.contains(&player) {
            return (true, None);
        }
        if self.bypass_effect(player).is_some_and(|perms| policy.check(perms)) {
            return (true, None);
        }
        if self
            .role_permissions(player, door)
            .is_some_and(|perms| policy.check(perms))
        {
            return (true, None);
        }
        match self.item_permissions(player, door) {
            Some((perms, kind, serial)) => (policy.check(perms), Some((kind, serial))),
            None => (false, None),
        }
    }

    /// KeycardPickup.ProcessCollision with a KeycardButton of door `i`. The
    /// item template grants the permissions: a custom card has none, and
    /// PermissionsUsedCallback is only set on items in an inventory.
    pub(crate) fn card_hits_button(&mut self, i: usize, kind: ItemType) {
        let door = &self.doors.list[i];
        if door.vars.locks != 0 || !self.doors.allow_interacting(i) {
            return;
        }
        let levels = items().get(&(kind as i32)).and_then(|item| item.keycard);
        if door.policy.check(levels.map_or(0, |[c, a, admin]| keycard_levels(c, a, admin))) {
            let target = !door.vars.target;
            self.door_set_target(i, target);
        }
    }

    /// DoorPermissionsPolicyExtensions.GetCombinedPermissions.
    pub(super) fn combined_permissions(&self, player: u32, door: usize) -> u16 {
        if self.doors.bypass.contains(&player) {
            return flags::ALL;
        }
        self.role_permissions(player, door).unwrap_or(0)
            | self.bypass_effect(player).unwrap_or(0)
            | self
                .item_permissions(player, door)
                .map_or(0, |(perms, ..)| perms)
    }

    /// IDoorPermissionRequester outside a DoorVariant (panel, locker, generator).
    /// A single-use gate pass only supplies permissions to an actual door.
    pub(crate) fn facility_permissions(&self, player: u32) -> (u16, Callback) {
        if self.doors.bypass.contains(&player) {
            return (flags::ALL, None);
        }
        let mut flags = self.bypass_effect(player).unwrap_or(0);
        if self.current_role(player).is_some_and(|r|
            r.role != Role::Scp079
                && (r.role.team() == Team::Scps || crate::movement::visibility::flamingo(r.role))) {
            flags |= flags::SCP_OVERRIDE;
        }
        let Some((kind, serial)) = self.held_item(player) else { return (flags, None) };
        let Some(item) = items().get(&(kind as i32)) else { return (flags, None) };
        if let Some([c, a, admin]) = item.keycard {
            flags |= keycard_levels(c, a, admin);
        } else if data_is_custom_keycard(kind) {
            flags |= self.custom_permissions(serial);
        } else {
            return (flags, None);
        }
        (flags, Some((kind, serial)))
    }

    /// KeycardItem.OnUsed: AutosyncRpc to every ready client with the
    /// OnKeycardUsed subheader and the result.
    pub(crate) fn permission_used(&mut self, srv: &mut Server, callback: Callback, success: bool) {
        let Some((kind, serial)) = callback else {
            return;
        };
        self.animation_cue(crate::movement::bodies::Cue::Keycard(serial));
        srv_send_to_ready(srv, &keycard_used_message(kind, serial, success));
        if success && kind == ItemType::SurfaceAccessPass {
            self.single_use_card_used(serial);
        }
    }
}

/// KeycardItem with CustomPermsDetail (no predefined levels in items.json).
fn data_is_custom_keycard(kind: ItemType) -> bool {
    crate::inventory::template(kind).is_some_and(|t| t.cls.ends_with("KeycardItem"))
}

/// AutosyncMessage(serial, type, payload length, [OnKeycardUsed, success]).
pub(crate) fn keycard_used_message(kind: ItemType, serial: u16, success: bool) -> NetworkWriter {
    let mut w = NetworkWriter::new();
    w.write_u16(message_id("InventorySystem.Items.Autosync.AutosyncMessage"));
    w.write_u16(serial);
    w.write_u8(kind as i32 as u8);
    w.write_u8(2);
    w.write_u8(1);
    w.write_bool(success);
    w
}

fn srv_send_to_ready(srv: &mut Server, message: &NetworkWriter) {
    let ready: Vec<_> = srv
        .connections()
        .filter(|c| c.is_ready)
        .map(|c| c.id)
        .collect();
    for c in ready {
        srv.send_bytes(c, message.as_slice(), sl_core::RELIABLE);
    }
}
