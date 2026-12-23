//! Server view of a `NetworkIdentity`: ids, owner, observers, transform, component schema and
//! the per-frame serialization cache (`NetworkIdentitySerialization`).
use crate::ConnId;
use sl_mirror::{NetworkWriter, Quaternion, Vector3};

/// `Mirror.Visibility`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Default,
    ForceHidden,
    ForceShown,
}

/// Per-`NetworkBehaviour` settings that affect the wire (`syncDirection`, `syncMode`, `syncInterval`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ComponentMeta {
    /// `SyncDirection.ClientToServer`.
    pub client_to_server: bool,
    /// `SyncMode.Owner`.
    pub owner_only: bool,
    /// `syncInterval` in seconds (prefab value).
    pub sync_interval: f32,
}

pub(crate) struct SerializationCache {
    pub frame: u64,
    pub owner: NetworkWriter,
    pub observers: NetworkWriter,
}

pub struct Identity {
    pub net_id: u32,
    pub scene_id: u64,
    pub asset_id: u32,
    /// `connectionToClient`.
    pub(crate) owner: Option<ConnId>,
    /// `observers` (insertion order, like the C# dictionary).
    pub(crate) observers: Vec<ConnId>,
    pub visibility: Visibility,
    /// `serverOnly`: never sent to clients.
    pub server_only: bool,
    /// `gameObject.activeSelf`.
    pub active: bool,
    pub position: Vector3,
    pub rotation: Quaternion,
    pub scale: Vector3,
    pub components: Vec<ComponentMeta>,
    /// `NetworkBehaviour.lastSyncTime` per component.
    pub(crate) last_sync: Vec<f64>,
    pub(crate) cache: SerializationCache,
    /// Free-form tag for logs (`gameObject.name`).
    pub name: String,
}

impl Identity {
    /// New unspawned identity (`netId == 0`).
    pub fn new(asset_id: u32, scene_id: u64, components: Vec<ComponentMeta>) -> Self {
        let n = components.len();
        Self {
            net_id: 0,
            scene_id,
            asset_id,
            owner: None,
            observers: Vec::new(),
            visibility: Visibility::Default,
            server_only: false,
            active: true,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            components,
            last_sync: vec![0.0; n],
            cache: SerializationCache { frame: u64::MAX, owner: NetworkWriter::new(), observers: NetworkWriter::new() },
            name: String::new(),
        }
    }

    pub fn with_transform(mut self, position: Vector3, rotation: Quaternion) -> Self {
        self.position = position;
        self.rotation = rotation;
        self
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn owner(&self) -> Option<ConnId> {
        self.owner
    }

    pub fn observers(&self) -> &[ConnId] {
        &self.observers
    }

    pub fn is_observed_by(&self, conn: ConnId) -> bool {
        self.observers.contains(&conn)
    }

    /// `NetworkIdentity.Reset` fields kept by the server after an unspawn.
    pub(crate) fn reset(&mut self) {
        self.net_id = 0;
        self.owner = None;
        self.observers.clear();
        self.cache.frame = u64::MAX;
    }
}
