//! State shared between the game loop and the preauth task.
use crate::idle::IdleMode;
use parking_lot::{Mutex, RwLock};
use sl_auth::bans::{BanHandler, BanType};
use sl_auth::preauth::{BanDetails, PreauthEvent, PreauthHooks, PluginVerdict, SharedPreauth};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

pub struct Shared {
    pub idle: Mutex<IdleMode>,
    /// `LiteNetLib4MirrorCore.Host.ConnectedPeersCount`.
    pub connected_peers: AtomicUsize,
    /// `CustomNetworkManager.IsVerified`.
    pub verified: AtomicBool,
    /// `ServerConsole.Password`: the verification token of the public server list.
    pub token: RwLock<String>,
    /// `ServerConsole.Ip`.
    pub ip: RwLock<String>,
    /// `NetworkServer.active`.
    pub server_active: AtomicBool,
    pub preauth: Arc<SharedPreauth>,
    /// ServerLogs lines of the transport, and whether each is an AuthRateLimit.
    pub network_logs: Mutex<Vec<(String, bool)>>,
    pub bans: std::sync::OnceLock<BanHandler>,
    pub mutes: RwLock<HashSet<String>>,
    pub mute_path: RwLock<Option<std::path::PathBuf>>,
    /// `WhiteList.Users` + `WhiteList.WhitelistEnabled`.
    pub whitelist: RwLock<HashSet<String>>,
    pub whitelist_enabled: AtomicBool,
    /// `ReservedSlot.Users`.
    pub reserved_slots: RwLock<HashSet<String>>,
    /// `PlayerAuthenticationManager.OnlineMode`.
    pub online_mode: AtomicBool,
    /// `PermissionsHandler.BanTeamSlots` / `BanTeamBypassGeo` (config_remoteadmin).
    pub ban_team_slots: AtomicBool,
    pub ban_team_bypass_geo: AtomicBool,
}

impl Shared {
    pub fn new(idle: IdleMode) -> Arc<Self> {
        Arc::new(Self {
            idle: Mutex::new(idle),
            connected_peers: AtomicUsize::new(0),
            verified: AtomicBool::new(false),
            token: RwLock::default(),
            ip: RwLock::default(),
            server_active: AtomicBool::new(false),
            preauth: Arc::new(SharedPreauth::default()),
            network_logs: Default::default(),
            bans: Default::default(),
            mutes: RwLock::default(),
            mute_path: RwLock::default(),
            whitelist: RwLock::new(HashSet::new()),
            whitelist_enabled: AtomicBool::new(false),
            reserved_slots: RwLock::new(HashSet::new()),
            online_mode: AtomicBool::new(true),
            ban_team_slots: AtomicBool::new(false),
            ban_team_bypass_geo: AtomicBool::new(false),
        })
    }

    fn active(&self) -> bool {
        self.server_active.load(Ordering::Relaxed)
    }
}

impl sl_game::Moderation for Shared {
    fn verified(&self) -> bool {
        self.verified.load(Ordering::Relaxed)
    }
    fn has_token(&self) -> bool {
        !self.token.read().is_empty()
    }
    fn bans(&self) -> Option<&BanHandler> {
        self.bans.get()
    }
    fn set_muted(&self, user: &str, intercom: bool, mute: bool) -> std::io::Result<()> {
        let key = if intercom { format!("ICOM-{user}") } else { user.to_owned() };
        let mut current = self.mutes.write();
        let mut next = current.clone();
        let changed = if mute { next.insert(key) } else { next.remove(&key) };
        if changed {
            if let Some(path) = self.mute_path.read().as_ref() {
                let mut lines: Vec<_> = next.iter().map(String::as_str).collect();
                lines.sort_unstable();
                std::fs::write(path, lines.join("\n"))?;
            }
            *current = next;
        }
        Ok(())
    }
    fn muted(&self, user: &str, intercom: bool) -> bool {
        let id = user.trim();
        if intercom {
            self.mutes.read().contains(&format!("ICOM-{id}"))
        } else {
            self.mutes.read().contains(id)
        }
    }
}

/// Preauth hooks backed by [`Shared`].
pub struct Hooks(pub Arc<Shared>);

impl PreauthHooks for Hooks {
    fn query_ban(&self, user_id: Option<&str>, ip: &str) -> (Option<BanDetails>, Option<BanDetails>) {
        let Some(bans) = self.0.bans.get() else { return (None, None) };
        (user_id.and_then(|id| bans.query(BanType::UserId, id)), bans.query(BanType::Ip, ip))
    }
    fn is_whitelisted(&self, user_id: &str) -> bool {
        !self.0.whitelist_enabled.load(Ordering::Relaxed) || self.is_on_whitelist(user_id)
    }
    fn is_on_whitelist(&self, user_id: &str) -> bool {
        self.0.whitelist.read().contains(user_id)
    }
    fn has_reserved_slot(&self, user_id: &str) -> bool {
        self.0.reserved_slots.read().contains(user_id.trim()) || !self.0.online_mode.load(Ordering::Relaxed)
    }
    fn server_verified(&self) -> bool {
        self.0.verified.load(Ordering::Relaxed)
    }
    // Verified servers can't turn these two off (PermissionsHandler).
    fn ban_team_slots(&self) -> bool {
        self.0.ban_team_slots.load(Ordering::Relaxed) || self.server_verified()
    }
    fn ban_team_bypass_geo(&self) -> bool {
        self.0.ban_team_bypass_geo.load(Ordering::Relaxed) || self.server_verified()
    }
    fn log(&self, msg: &str) {
        tracing::info!("{msg}");
        // The lines CustomLiteNetLib4MirrorTransport also sends to ServerLogs.
        let entry = if msg.contains(" preauthenticated from endpoint ") {
            (msg.strip_prefix("Player ").unwrap_or(msg), false)
        } else if msg.contains(" tried to connect from") && !msg.starts_with("Player tried") {
            (msg, false)
        } else if msg.starts_with("Incoming connection from endpoint ") && msg.contains("the rate limit") {
            (msg, true)
        } else {
            return;
        };
        self.0.network_logs.lock().push((entry.0.into(), entry.1));
    }
    fn on_preauthenticating(&self, e: &PreauthEvent) -> PluginVerdict {
        // PlayerEvents.OnPreAuthenticating is for plugins.
        PluginVerdict::Allow { can_join: e.can_join }
    }
    fn disable_idle_mode(&self) {
        self.0.idle.lock().preauth_disable(self.0.active());
    }
    fn reset_idle_mode(&self) {
        if self.0.connected_peers.load(Ordering::Relaxed) == 0 {
            self.0.idle.lock().set(true, self.0.active());
        }
    }
}

#[test]
fn verified_servers_always_let_the_global_banning_team_in() {
    let shared = Shared::new(IdleMode::new(false, 0, 0, 1));
    let hooks = Hooks(shared.clone());
    assert!(!hooks.ban_team_slots() && !hooks.ban_team_bypass_geo());
    shared.verified.store(true, Ordering::Relaxed);
    assert!(hooks.ban_team_slots() && hooks.ban_team_bypass_geo());
}

#[test]
fn preauth_and_auth_read_the_same_live_ban_files() {
    use sl_game::Moderation;
    let dir = std::env::temp_dir().join(format!(
        "sl-shared-bans-{}-{}", std::process::id(), sl_netlib::time::utc_ticks()
    ));
    let shared = Shared::new(IdleMode::new(false, 0, 0, 1));
    let bans = shared.bans.get_or_init(|| BanHandler::open(&dir).unwrap());
    let hooks = Hooks(shared.clone());
    assert!(!shared.banned("7@steam"));
    bans.issue(BanType::UserId, "7@steam", "Test", "Host", "user", 60).unwrap();
    bans.issue(BanType::Ip, "192.0.2.1", "Test", "Host", "ip", 60).unwrap();
    let (user, ip) = hooks.query_ban(Some("7@steam"), "192.0.2.1");
    assert_eq!(user.unwrap().reason, "user");
    assert_eq!(ip.unwrap().reason, "ip");
    assert!(shared.banned("7@steam"));
    std::fs::write(dir.join("UserIdBans.txt"), "").unwrap();
    assert!(!shared.banned("7@steam"));
    assert!(hooks.query_ban(None, "192.0.2.1").1.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}
