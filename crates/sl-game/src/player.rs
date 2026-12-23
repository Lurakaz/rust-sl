//! ReferenceHub component order is part of the protocol.
use crate::state::*;
use crate::roles::PlayerRoleManager;
use crate::stats::PlayerStats;
use crate::world::{Behaviour, Component};
use sl_core::{ComponentMeta, Identity};
use std::sync::OnceLock;

pub const ASSET_ID: u32 = 3816198336;

macro_rules! layout {
    ($($ty:ident => $name:literal),+ $(,)?) => {
        const NAMES: &[&str] = &[$($name),+];
        pub(crate) fn components() -> Vec<Component> {
            vec![$(Component::new($ty::default())),+]
        }
    }
}
layout! {
    ServerRoles => "ServerRoles",
    CharacterClassManager => "CharacterClassManager",
    PlayerEffectsController => "PlayerEffectsController",
    NicknameSync => "NicknameSync",
    HintDisplay => "Hints.HintDisplay",
    AmbientSoundPlayer => "AmbientSoundPlayer",
    BloodDrawer => "BloodDrawer",
    PlayerAuthenticationManager => "CentralAuth.PlayerAuthenticationManager",
    EncryptedChannelManager => "EncryptedChannelManager",
    QueryProcessor => "RemoteAdmin.QueryProcessor",
    Broadcast => "Broadcast",
    GameConsoleTransmission => "GameConsoleTransmission",
    CheaterReport => "CheaterReport",
    VersionCheck => "VersionCheck",
    ServerTime => "ServerTime",
    PlayerRateLimitHandler => "Security.PlayerRateLimitHandler",
    ReferenceHub => "ReferenceHub",
    AspectRatioSync => "AspectRatioSync",
    InteractionCoordinator => "Interactables.InteractionCoordinator",
    Inventory => "InventorySystem.Inventory",
    SearchCoordinator => "InventorySystem.Searching.SearchCoordinator",
    PlayerIpOverride => "PlayerIpOverride",
    PlayerStats => "PlayerStatsSystem.PlayerStats",
    PlayerRoleManager => "PlayerRoles.PlayerRoleManager",
}

pub fn identity() -> Identity {
    static META: OnceLock<Vec<ComponentMeta>> = OnceLock::new();
    let meta = META.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../data/prefabs.json")).unwrap();
        let player = data
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["assetId"] == ASSET_ID)
            .unwrap();
        let behaviours = player["behaviours"].as_array().unwrap();
        assert_eq!(behaviours.len(), NAMES.len());
        behaviours
            .iter()
            .zip(NAMES)
            .map(|(b, name)| {
                assert_eq!(b["class"], *name);
                ComponentMeta {
                    owner_only: b["syncMode"] == 1,
                    client_to_server: b["syncDirection"] == 1,
                    sync_interval: b["syncInterval"].as_f64().unwrap() as f32,
                }
            })
            .collect()
    });
    // Facility has no registered start position. Player uses the identity transform.
    Identity::new(ASSET_ID, 0, meta.clone()).named("Player")
}

macro_rules! empty {
    ($($ty:ident),+ $(,)?) => {$(
        #[derive(Default)]
        struct $ty;
        impl Behaviour for $ty {}
    )+}
}
empty!(
    HintDisplay,
    AmbientSoundPlayer,
    BloodDrawer,
    Broadcast,
    GameConsoleTransmission,
    CheaterReport,
    VersionCheck,
    PlayerRateLimitHandler,
    InteractionCoordinator,
    PlayerIpOverride,
);

#[test]
fn prefab_order_and_flags() {
    let prefab = identity();
    assert_eq!(components().len(), 24);
    for (i, c) in prefab.components.iter().enumerate() {
        assert!(!c.client_to_server);
        assert_eq!(c.owner_only, i == 17);
        assert_eq!(c.sync_interval, if i == 2 { 0. } else { 0.1 });
    }
}
