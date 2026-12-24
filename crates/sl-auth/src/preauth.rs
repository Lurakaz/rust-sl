//! Connection-request gate. Port of `CustomLiteNetLib4MirrorTransport.ProcessConnectionRequest`
//! (+ `CheckIpRateLimit`, `CheckUserRateLimit`, `IsServerFull`, `HasReservedSlot`) and the timers in
//! `IncomingConnectionRateLimitClearer.cs`.
//!
//! The C# runs this on a dedicated thread; here [`Preauthenticator`] is owned by one task and fed
//! requests sequentially, so its counters need no synchronization. Maps read by game logic
//! later (`UserIds`, `UserIdFastReload`, real IPs) live in [`SharedPreauth`] (DashMap).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use rand::RngCore;
use sl_netlib::{NetDataReader, NetDataWriter};

use crate::ecdsa;
use crate::keys::CentralKey;
use crate::rejection::{ChallengeType, PreauthFlags, RejectionReason as R};

/// `GameCore.Version` of the build we are compatible with.
#[derive(Clone, Copy, Debug)]
pub struct GameVersion {
    pub major: u8,
    pub minor: u8,
    pub revision: u8,
}

pub const VERSION: GameVersion = GameVersion { major: 15, minor: 0, revision: 0 };

/// `Version.CompatibilityCheck`.
pub fn compatibility_check(s: GameVersion, c_major: u8, c_minor: u8, c_rev: u8, c_backward: bool, c_backward_rev: u8) -> bool {
    if s.major != c_major || s.minor != c_minor {
        return false;
    }
    if !c_backward {
        return s.revision == c_rev;
    }
    s.revision >= c_backward_rev && s.revision <= c_rev
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeoblockingMode {
    None,
    Whitelist,
    Blacklist,
}

/// Preauth configuration (config_gameplay keys noted per field).
#[derive(Clone, Debug)]
pub struct PreauthConfig {
    pub online_mode: bool,
    /// `preauth_challenge`
    pub use_challenge: bool,
    /// `preauth_challenge_mode`
    pub challenge_mode: ChallengeType,
    /// `preauth_challenge_base_length`
    pub challenge_init_len: u16,
    /// `preauth_challenge_secret_length` (forced 0 in Reply mode)
    pub challenge_secret_len: u16,
    pub ip_rate_limiting: bool,
    pub user_rate_limiting: bool,
    pub use_global_bans: bool,
    pub geoblocking: GeoblockingMode,
    pub geoblock_ignore_whitelisted: bool,
    pub geoblocking_list: Vec<String>,
    pub display_preauth_logs: bool,
    pub delay_time: u8,
    pub ip_passthrough_enabled: bool,
    pub trusted_proxies: Vec<IpAddr>,
    pub use_reserved_slots: bool,
    pub slots: usize,
    pub reserved_slots: usize,
    pub rejection_threshold: u32,
    pub issued_threshold: u32,
    /// Transport `reconnectDelay` (ms), used by the overload heuristic.
    pub reconnect_delay: u64,
    /// `ip_ratelimit_window`
    pub ip_ratelimit_window: u16,
    /// `userid_ratelimit_window`
    pub userid_ratelimit_window: u16,
    /// `preauth_challenge_time_window`
    pub challenge_time_window: u16,
    /// `preauth_challenge_clean_period`
    pub challenge_clean_period: u16,
}

impl Default for PreauthConfig {
    fn default() -> Self {
        Self {
            online_mode: true,
            use_challenge: true,
            challenge_mode: ChallengeType::Reply,
            challenge_init_len: 16,
            challenge_secret_len: 0,
            ip_rate_limiting: true,
            user_rate_limiting: true,
            use_global_bans: true,
            geoblocking: GeoblockingMode::None,
            geoblock_ignore_whitelisted: true,
            geoblocking_list: Vec::new(),
            display_preauth_logs: true,
            delay_time: 3,
            ip_passthrough_enabled: false,
            trusted_proxies: Vec::new(),
            use_reserved_slots: true,
            slots: 20,
            reserved_slots: 0,
            rejection_threshold: 60,
            issued_threshold: 50,
            reconnect_delay: 1200, // prefab (data/network_manager.json)
            ip_ratelimit_window: 3,
            userid_ratelimit_window: 5,
            challenge_time_window: 8,
            challenge_clean_period: 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BanDetails {
    pub expires: i64,
    pub reason: String,
}

/// Outcome of a plugin `PlayerPreAuthenticating` handler.
pub enum PluginVerdict {
    Allow { can_join: bool },
    Deny { custom_reject: Option<Vec<u8>>, force: bool },
}

/// Data passed to plugin hooks (`PlayerPreAuthenticatingEventArgs`).
pub struct PreauthEvent<'a> {
    pub can_join: bool,
    pub user_id: &'a str,
    pub ip: &'a str,
    pub expiration: i64,
    pub flags: PreauthFlags,
    pub region: &'a str,
    pub signature: Option<&'a [u8]>,
    pub addr: SocketAddr,
    /// Offset into the request data where plugin-readable payload starts.
    pub read_position: usize,
}

/// External systems the gate consults (bans, whitelist, reserved slots, plugins, idle mode).
pub trait PreauthHooks: Send {
    /// `BanHandler.QueryBan(userId, ip)` -> (user ban, ip ban).
    fn query_ban(&self, user_id: Option<&str>, ip: &str) -> (Option<BanDetails>, Option<BanDetails>);
    /// `WhiteList.IsWhitelisted` (true when whitelist disabled).
    fn is_whitelisted(&self, user_id: &str) -> bool;
    /// `WhiteList.IsOnWhitelist`.
    fn is_on_whitelist(&self, user_id: &str) -> bool;
    /// `ReservedSlot.HasReservedSlot`.
    fn has_reserved_slot(&self, user_id: &str) -> bool;
    /// `CustomNetworkManager.IsVerified`.
    fn server_verified(&self) -> bool;
    /// `PermissionsHandler.BanTeamSlots`.
    fn ban_team_slots(&self) -> bool;
    /// `PermissionsHandler.BanTeamBypassGeo`.
    fn ban_team_bypass_geo(&self) -> bool;
    /// LabApi `PlayerEvents.OnPreAuthenticating`.
    fn on_preauthenticating(&self, _e: &PreauthEvent) -> PluginVerdict {
        PluginVerdict::Allow { can_join: _e.can_join }
    }
    /// LabApi `PlayerEvents.OnPreAuthenticated`.
    fn on_preauthenticated(&self, _e: &PreauthEvent) {}
    /// `PreauthDisableIdleMode`.
    fn disable_idle_mode(&self) {}
    /// `ResetIdleMode` (enter idle if no peers).
    fn reset_idle_mode(&self) {}
    fn log(&self, msg: &str) {
        tracing::info!("{msg}");
    }
}

#[derive(Clone, Debug)]
pub struct PreauthItem {
    pub user_id: String,
    pub added: Instant,
}

/// State shared with game logic (`PlayerAuthenticationManager`, `RoundRestart`).
#[derive(Default)]
pub struct SharedPreauth {
    pub user_ids: DashMap<SocketAddr, PreauthItem>,
    pub user_id_fast_reload: DashMap<String, ()>,
    /// LiteNetLib peer id -> real ip reported by a trusted proxy.
    pub real_ip_addresses: DashMap<i32, String>,
}

/// Successful preauth.
#[derive(Clone, Debug)]
pub struct Accepted {
    pub user_id: String,
    pub real_ip: Option<String>,
    pub expiration: i64,
    pub flags: PreauthFlags,
    pub region: String,
    pub signature: Vec<u8>,
    pub read_position: usize,
}

#[derive(Clone, Debug)]
pub enum Decision {
    Accept(Option<Accepted>),
    /// `request.Reject(data)` (resent until acked).
    Reject(Vec<u8>),
    /// `request.RejectForce(data)`; empty data = drop silently.
    RejectForce(Vec<u8>),
}

struct ChallengeItem {
    added: Instant,
    valid_response: Vec<u8>,
}

/// Inputs from the transport at request time.
pub struct RequestCtx<'a> {
    pub addr: SocketAddr,
    pub data: &'a [u8],
    pub connected_peers: usize,
    pub pending_requests: usize,
}

pub struct Preauthenticator {
    pub cfg: PreauthConfig,
    pub shared: Arc<SharedPreauth>,
    central_key: Arc<CentralKey>,
    challenges: std::collections::HashMap<String, ChallengeItem>,
    user_rate_limit: std::collections::HashSet<String>,
    ip_rate_limit: std::collections::HashSet<IpAddr>,
    pub delay_connections: bool,
    pub verification_challenge: Option<String>,
    pub verification_response: Option<String>,
    rejected: u32,
    challenge_issued: u32,
    suppress_rejections: bool,
    suppress_issued: bool,
    delay_volume: u8,
    pre_verify_signatures: bool,
    last_preauth_speed_ms: u64,
    timers: Timers,
}

#[derive(Default)]
struct Timers {
    dict_cleanup: f32,
    ip_rate: f32,
    user_rate: f32,
    challenge: f32,
    delay_volume: f32,
    reject_supp: f32,
    issued_supp: f32,
}

fn w(reason: R) -> NetDataWriter {
    let mut w = NetDataWriter::new();
    w.put_u8(reason as u8);
    w
}

impl Preauthenticator {
    pub fn new(cfg: PreauthConfig, shared: Arc<SharedPreauth>, central_key: Arc<CentralKey>) -> Self {
        Self {
            cfg,
            shared,
            central_key,
            challenges: Default::default(),
            user_rate_limit: Default::default(),
            ip_rate_limit: Default::default(),
            delay_connections: true,
            verification_challenge: None,
            verification_response: None,
            rejected: 0,
            challenge_issued: 0,
            suppress_rejections: false,
            suppress_issued: false,
            delay_volume: 0,
            pre_verify_signatures: false,
            last_preauth_speed_ms: 1000,
            timers: Timers::default(),
        }
    }

    /// `DelayConnections` setter: disabling clears pending user ids.
    pub fn set_delay_connections(&mut self, v: bool, hooks: &dyn PreauthHooks) {
        if self.delay_connections != v {
            if !v {
                self.shared.user_ids.clear();
            }
            self.delay_connections = v;
            hooks.log(&if v {
                format!("Incoming connections will be now delayed by {} seconds.", self.cfg.delay_time)
            } else {
                "Incoming connections will be no longer delayed.".to_string()
            });
        }
    }

    /// `CustomNetworkManager`: `DelayVolumeThreshold = clamp(slots, 5, 125) * 2`.
    fn delay_volume_threshold(&self) -> u8 {
        (self.cfg.slots.clamp(5, 125) * 2) as u8
    }

    fn bump_rejected(&mut self) {
        self.rejected += 1;
        if self.rejected > self.cfg.rejection_threshold {
            self.suppress_rejections = true;
        }
    }

    /// C#'s outer `catch`: any throw while reading the request -> `RejectForce(Error)`.
    fn outer_catch(&mut self, addr: SocketAddr, why: &str, hooks: &dyn PreauthHooks) -> Decision {
        self.bump_rejected();
        if !self.suppress_rejections {
            hooks.log(&format!("Player from endpoint {addr} failed to preauthenticate: {why}"));
        }
        Decision::RejectForce(w(R::Error).into_inner())
    }

    /// `TryGetString` with the C# throw-on-invalid-UTF-8 behaviour.
    fn read_str(&mut self, r: &mut NetDataReader, addr: SocketAddr, hooks: &dyn PreauthHooks) -> Result<Option<String>, Decision> {
        r.try_string_checked().map_err(|_| self.outer_catch(addr, "invalid UTF-8 in string", hooks))
    }

    /// `Put(string)` that maps the C# overflow throw to `RejectForce(Error)`.
    fn put_str(&mut self, out: &mut NetDataWriter, v: &str, addr: SocketAddr, hooks: &dyn PreauthHooks) -> Result<(), Decision> {
        out.try_put_str(v).map(|_| ()).map_err(|_| self.outer_catch(addr, "string too long", hooks))
    }

    fn logs(&self) -> bool {
        !self.suppress_rejections && self.cfg.display_preauth_logs
    }

    fn check_ip_rate_limit(&mut self, addr: SocketAddr, hooks: &dyn PreauthHooks) -> Result<(), Decision> {
        if !self.cfg.ip_rate_limiting {
            return Ok(());
        }
        if self.ip_rate_limit.contains(&addr.ip()) {
            self.bump_rejected();
            if !self.suppress_rejections && !self.suppress_issued {
                hooks.log(&format!("Incoming connection from endpoint {addr} rejected due to exceeding the rate limit."));
            }
            return Err(Decision::RejectForce(w(R::RateLimit).into_inner()));
        }
        self.ip_rate_limit.insert(addr.ip());
        Ok(())
    }

    fn check_user_rate_limit(&mut self, user_id: &str, ep: &str, hooks: &dyn PreauthHooks) -> Result<(), Decision> {
        if !self.cfg.user_rate_limiting {
            return Ok(());
        }
        if self.user_rate_limit.contains(user_id) {
            self.bump_rejected();
            if self.logs() {
                hooks.log(&format!("Incoming connection from {user_id} ({ep}) rejected due to exceeding the rate limit."));
            }
            hooks.reset_idle_mode();
            return Err(Decision::RejectForce(w(R::RateLimit).into_inner()));
        }
        self.user_rate_limit.insert(user_id.to_string());
        Ok(())
    }

    fn has_reserved_slot(&self, user_id: &str, flags: PreauthFlags, peers: usize, hooks: &dyn PreauthHooks) -> bool {
        if flags.has(PreauthFlags::RESERVED_SLOT) && hooks.ban_team_slots() {
            return true;
        }
        if !self.cfg.use_reserved_slots || !hooks.has_reserved_slot(user_id) {
            return false;
        }
        (self.cfg.slots + self.cfg.reserved_slots) as i64 - peers as i64 > 0
    }

    fn is_server_full(&self, user_id: Option<&str>, flags: PreauthFlags, peers: usize, hooks: &dyn PreauthHooks) -> bool {
        if let Some(u) = user_id.filter(|u| !u.is_empty()) {
            if self.has_reserved_slot(u, flags, peers, hooks) {
                return false;
            }
        }
        peers >= self.cfg.slots
    }

    /// Entry point: decide what to do with one LiteNetLib connection request.
    pub fn process(&mut self, req: &RequestCtx, hooks: &dyn PreauthHooks) -> Decision {
        match self.process_inner(req, hooks) {
            Ok(d) | Err(d) => d,
        }
    }

    fn process_inner(&mut self, req: &RequestCtx, hooks: &dyn PreauthHooks) -> Result<Decision, Decision> {
        let addr = req.addr;
        let mut r = NetDataReader::new(req.data);

        let client_type = match r.try_u8() {
            Some(b) if b < 2 => b,
            _ => return Ok(Decision::RejectForce(w(R::InvalidToken).into_inner())),
        };
        if client_type == 1 {
            // VerificationService
            if let Some(ch) = self.verification_challenge.clone() {
                if self.read_str(&mut r, addr, hooks)?.as_deref() == Some(ch.as_str()) {
                    let mut out = w(R::VerificationAccepted);
                    let resp = self.verification_response.clone().unwrap_or_default();
                    self.put_str(&mut out, &resp, addr, hooks)?;
                    self.verification_challenge = None;
                    self.verification_response = None;
                    hooks.log("Verification challenge and response have been sent.\nThe system has successfully checked your server, a verification response will be printed to your console shortly, please allow up to 5 minutes.");
                    return Ok(Decision::Reject(out.into_inner()));
                }
            }
            self.bump_rejected();
            if self.logs() {
                hooks.log(&format!("Invalid verification challenge has been received from endpoint {addr}."));
            }
            return Ok(Decision::RejectForce(w(R::VerificationRejected).into_inner()));
        }

        // version
        let (Some(maj), Some(min), Some(rev), Some(backward)) = (r.try_u8(), r.try_u8(), r.try_u8(), r.try_bool()) else {
            return Ok(Decision::RejectForce(w(R::VersionMismatch).into_inner()));
        };
        let back_rev = if backward {
            match r.try_u8() {
                Some(b) => b,
                None => return Ok(Decision::RejectForce(w(R::VersionMismatch).into_inner())),
            }
        } else {
            0
        };
        if !compatibility_check(VERSION, maj, min, rev, backward, back_rev) {
            return Ok(Decision::RejectForce(w(R::VersionMismatch).into_inner()));
        }

        // challenge id + response
        let mut ok = true;
        let challenge_id = r.try_i32();
        if challenge_id.is_none() {
            ok = false;
        }
        let challenge_id = challenge_id.unwrap_or(0);
        let mut challenge_resp: Option<&[u8]> = None;
        if ok && challenge_id != 0 {
            match r.try_bytes_with_length() {
                Some(b) => challenge_resp = Some(b),
                None => ok = false,
            }
        }
        if !ok {
            return Ok(Decision::RejectForce(w(R::InvalidChallenge).into_inner()));
        }

        if self.cfg.use_challenge {
            if challenge_id == 0 || challenge_resp.is_none_or(|b| b.is_empty()) {
                return self.issue_challenge(&mut r, req, hooks);
            }
            let key = format!("{}-{}", addr.ip(), challenge_id);
            let Some(item) = self.challenges.get(&key) else {
                self.bump_rejected();
                if self.logs() {
                    hooks.log(&format!("Security challenge response of incoming connection from endpoint {addr} has been REJECTED (invalid Challenge ID)."));
                }
                return Ok(Decision::RejectForce(w(R::InvalidChallengeKey).into_inner()));
            };
            if challenge_resp.unwrap() != item.valid_response.as_slice() {
                self.bump_rejected();
                if self.logs() {
                    hooks.log(&format!("Security challenge response of incoming connection from endpoint {addr} has been REJECTED (invalid response)."));
                }
                return Ok(Decision::RejectForce(w(R::InvalidChallenge).into_inner()));
            }
            self.challenges.remove(&key);
            hooks.disable_idle_mode();
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Security challenge response of incoming connection from endpoint {addr} has been accepted."));
            }
        } else {
            self.check_ip_rate_limit(addr, hooks)?;
        }

        if self.delay_connections {
            hooks.disable_idle_mode();
            let mut out = w(R::Delay);
            out.put_u8(self.cfg.delay_time);
            self.delay_volume = self.delay_volume.saturating_add(1);
            if self.delay_volume < self.delay_volume_threshold() {
                if self.cfg.display_preauth_logs {
                    hooks.log(&format!("Delayed connection incoming from endpoint {addr} by {} seconds.", self.cfg.delay_time));
                }
                return Ok(Decision::Reject(out.into_inner()));
            }
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Force delayed connection incoming from endpoint {addr} by {} seconds.", self.cfg.delay_time));
            }
            return Ok(Decision::RejectForce(out.into_inner()));
        }

        let position = r.position();
        let ip_str = addr.ip().to_string();

        if !self.cfg.online_mode {
            return Ok(self.offline_mode(req, &ip_str, position, hooks));
        }

        let user_id = match self.read_str(&mut r, addr, hooks)? {
            Some(s) if !s.is_empty() => s,
            _ => return Ok(Decision::RejectForce(w(R::AuthenticationRequired).into_inner())),
        };
        let (Some(expiration), Some(flags_b), Some(region), Some(signature)) =
            (r.try_i64(), r.try_u8(), self.read_str(&mut r, addr, hooks)?, r.try_bytes_with_length())
        else {
            return Ok(Decision::RejectForce(w(R::Error).into_inner()));
        };
        let real_ip: Option<String> = if self.cfg.ip_passthrough_enabled && self.cfg.trusted_proxies.contains(&addr.ip()) {
            self.read_str(&mut r, addr, hooks)?
        } else {
            None
        };
        let ep_text = match &real_ip {
            Some(ip) => format!("{ip} [routed via {addr}]"),
            None => addr.to_string(),
        };
        let flags = PreauthFlags(flags_b);

        let Some(key) = self.central_key.get() else {
            // C#: VerifyBytes throws on null key -> caught -> InvalidToken.
            return Ok(self.invalid_token(&ep_text, "central server public key not loaded", hooks));
        };
        let signed = format!("{user_id};{flags_b};{region};{expiration}");
        if !ecdsa::verify_bytes(&signed, signature, &key) {
            self.bump_rejected();
            if self.logs() {
                hooks.log(&format!("Player from endpoint {ep_text} sent preauthentication token with invalid digital signature."));
            }
            hooks.reset_idle_mode();
            return Ok(Decision::RejectForce(w(R::InvalidToken).into_inner()));
        }
        if sl_netlib::time::unix_seconds() > expiration {
            self.bump_rejected();
            if self.logs() {
                hooks.log(&format!("Player from endpoint {ep_text} sent expired preauthentication token."));
                hooks.log("Make sure that time and timezone set on server is correct. We recommend synchronizing the time.");
            }
            hooks.reset_idle_mode();
            return Ok(Decision::RejectForce(w(R::ExpiredAuth).into_inner()));
        }
        if !self.cfg.use_challenge {
            self.check_user_rate_limit(&user_id, &ep_text, hooks)?;
        }
        let verified = hooks.server_verified();
        if !flags.has(PreauthFlags::IGNORE_BANS) || !verified {
            let ban_ip = real_ip.clone().unwrap_or_else(|| ip_str.clone());
            let (user_ban, ip_ban) = hooks.query_ban(Some(&user_id), &ban_ip);
            if user_ban.is_some() || ip_ban.is_some() {
                self.bump_rejected();
                if self.logs() {
                    hooks.log(&format!(
                        "{} {user_id} tried to connect from{} endpoint {ep_text}.",
                        if user_ban.is_none() { "Player" } else { "Banned player" },
                        if ip_ban.is_none() { "" } else { " banned" }
                    ));
                }
                let ban = user_ban.as_ref().or(ip_ban.as_ref()).unwrap();
                let mut out = w(R::Banned);
                out.put_i64(ban.expires);
                let reason = ban.reason.clone();
                self.put_str(&mut out, &reason, addr, hooks)?;
                hooks.reset_idle_mode();
                return Ok(Decision::Reject(out.into_inner()));
            }
        }
        if flags.has(PreauthFlags::AUTH_REJECTED) {
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Player {user_id} ({ep_text}) kicked due to auth rejection by central server."));
            }
            hooks.reset_idle_mode();
            return Ok(Decision::Reject(w(R::CentralServerAuthRejected).into_inner()));
        }
        if flags.has(PreauthFlags::GLOBALLY_BANNED) && (verified || self.cfg.use_global_bans) {
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Player {user_id} ({ep_text}) kicked due to an active global ban."));
            }
            hooks.reset_idle_mode();
            return Ok(Decision::Reject(w(R::GloballyBanned).into_inner()));
        }
        if (!flags.has(PreauthFlags::IGNORE_WHITELIST) || !verified) && !hooks.is_whitelisted(&user_id) {
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Player {user_id} tried joined from endpoint {ep_text}, but is not whitelisted."));
            }
            hooks.reset_idle_mode();
            return Ok(Decision::Reject(w(R::NotWhitelisted).into_inner()));
        }
        if self.cfg.geoblocking != GeoblockingMode::None
            && (!flags.has(PreauthFlags::IGNORE_GEOBLOCK) || !hooks.ban_team_bypass_geo())
            && (!self.cfg.geoblock_ignore_whitelisted || !hooks.is_on_whitelist(&user_id))
        {
            let listed = self.cfg.geoblocking_list.iter().any(|c| c == &region);
            let blocked = match self.cfg.geoblocking {
                GeoblockingMode::Whitelist => !listed,
                GeoblockingMode::Blacklist => listed,
                GeoblockingMode::None => false,
            };
            if blocked {
                self.bump_rejected();
                if self.logs() {
                    hooks.log(&format!("Player {user_id} ({ep_text}) tried joined from blocked country {region}."));
                }
                hooks.reset_idle_mode();
                return Ok(Decision::RejectForce(w(R::Geoblocked).into_inner()));
            }
        }

        self.shared.user_id_fast_reload.remove(&user_id);
        let event_ip = real_ip.clone().unwrap_or_else(|| ip_str.clone());
        let can_join = !self.is_server_full(Some(&user_id), flags, req.connected_peers, hooks);
        let ev = PreauthEvent {
            can_join,
            user_id: &user_id,
            ip: &event_ip,
            expiration,
            flags,
            region: &region,
            signature: Some(signature),
            addr,
            read_position: position,
        };
        match hooks.on_preauthenticating(&ev) {
            PluginVerdict::Deny { custom_reject: Some(d), force: true } => Ok(Decision::RejectForce(d)),
            PluginVerdict::Deny { custom_reject: Some(d), force: false } => Ok(Decision::Reject(d)),
            PluginVerdict::Deny { custom_reject: None, .. } => Ok(Decision::RejectForce(w(R::Error).into_inner())),
            PluginVerdict::Allow { can_join: false } => {
                hooks.reset_idle_mode();
                Ok(Decision::Reject(w(R::ServerFull).into_inner()))
            }
            PluginVerdict::Allow { can_join: true } => {
                self.shared.user_ids.insert(addr, PreauthItem { user_id: user_id.clone(), added: Instant::now() });
                hooks.log(&format!("Player {user_id} preauthenticated from endpoint {ep_text}."));
                hooks.disable_idle_mode();
                hooks.on_preauthenticated(&ev);
                Ok(Decision::Accept(Some(Accepted {
                    user_id: user_id.clone(),
                    real_ip,
                    expiration,
                    flags,
                    region: region.clone(),
                    signature: signature.to_vec(),
                    read_position: position,
                })))
            }
        }
    }

    fn invalid_token(&mut self, ep: &str, why: &str, hooks: &dyn PreauthHooks) -> Decision {
        self.bump_rejected();
        if self.logs() {
            hooks.log(&format!("Player from endpoint {ep} sent an invalid preauthentication token. {why}"));
        }
        hooks.reset_idle_mode();
        Decision::RejectForce(w(R::InvalidToken).into_inner())
    }

    fn offline_mode(&mut self, req: &RequestCtx, ip: &str, position: usize, hooks: &dyn PreauthHooks) -> Decision {
        let (_, ip_ban) = hooks.query_ban(None, ip);
        if let Some(b) = ip_ban {
            if self.cfg.display_preauth_logs {
                hooks.log(&format!("Player tried to connect from banned endpoint {}.", req.addr));
            }
            let mut out = w(R::Banned);
            out.put_i64(b.expires);
            if let Err(d) = self.put_str(&mut out, &b.reason, req.addr, hooks) {
                return d;
            }
            hooks.reset_idle_mode();
            return Decision::RejectForce(out.into_inner());
        }
        let ev = PreauthEvent {
            can_join: !self.is_server_full(None, PreauthFlags::default(), req.connected_peers, hooks),
            user_id: "",
            ip,
            expiration: 0,
            flags: PreauthFlags::default(),
            region: "",
            signature: None,
            addr: req.addr,
            read_position: position,
        };
        match hooks.on_preauthenticating(&ev) {
            PluginVerdict::Deny { custom_reject: Some(d), force: true } => Decision::RejectForce(d),
            PluginVerdict::Deny { custom_reject: Some(d), force: false } => Decision::Reject(d),
            PluginVerdict::Deny { custom_reject: None, .. } => Decision::RejectForce(w(R::Error).into_inner()),
            PluginVerdict::Allow { can_join: true } => {
                hooks.disable_idle_mode();
                hooks.on_preauthenticated(&ev);
                Decision::Accept(None)
            }
            PluginVerdict::Allow { can_join: false } => {
                hooks.reset_idle_mode();
                Decision::Reject(w(R::ServerFull).into_inner())
            }
        }
    }

    /// No/empty challenge response: verify token (online mode) and hand out a challenge.
    fn issue_challenge(&mut self, r: &mut NetDataReader, req: &RequestCtx, hooks: &dyn PreauthHooks) -> Result<Decision, Decision> {
        let addr = req.addr;
        if self.cfg.online_mode {
            let user_id = match self.read_str(r, addr, hooks)? {
                Some(u) if u.contains('@') => u,
                _ => {
                    self.bump_rejected();
                    if self.logs() {
                        hooks.log(&format!("REJECTED challenge request from endpoint {addr} due to missing PreAuthentication data."));
                    }
                    // C# leaves the request unanswered when suppressed; an empty force-reject is
                    // wire-identical (nothing sent) without leaking the pending request.
                    return Ok(Decision::RejectForce(if self.suppress_rejections { Vec::new() } else { w(R::InvalidToken).into_inner() }));
                }
            };
            // C# uses throwing getters here: malformed -> outer catch -> Error.
            let (Some(expiration), Some(flags), Some(region), Some(sig)) = (r.try_i64(), r.try_u8(), self.read_str(r, addr, hooks)?, r.try_bytes_with_length()) else {
                self.bump_rejected();
                return Ok(Decision::RejectForce(w(R::Error).into_inner()));
            };
            let overloaded = req.pending_requests as u64 >= self.cfg.reconnect_delay / self.last_preauth_speed_ms;
            let mut valid = false;
            if !overloaded || self.pre_verify_signatures {
                let t = Instant::now();
                valid = self
                    .central_key
                    .get()
                    .is_some_and(|k| ecdsa::verify_bytes(&format!("{user_id};{flags};{region};{expiration}"), sig, &k));
                self.last_preauth_speed_ms = (t.elapsed().as_millis() as u64).max(1);
                if overloaded {
                    self.pre_verify_signatures = false;
                }
            }
            if !overloaded && !valid {
                self.bump_rejected();
                if self.logs() {
                    hooks.log(&format!("REJECTED challenge request from endpoint {addr} due to invalid digital signature."));
                }
                return Ok(Decision::RejectForce(if self.suppress_rejections { Vec::new() } else { w(R::InvalidToken).into_inner() }));
            }
            if !overloaded {
                self.check_user_rate_limit(&user_id, &addr.to_string(), hooks)?;
            }
        }
        self.check_ip_rate_limit(addr, hooks)?;

        let mut rng = rand::rngs::OsRng;
        let mut id = 0i32;
        let mut key = String::new();
        for attempt in 0..3 {
            id = rng.next_u32() as i32;
            if id == 0 {
                id = 1;
            }
            key = format!("{}-{}", addr.ip(), id);
            if !self.challenges.contains_key(&key) {
                break;
            }
            if attempt == 2 {
                if self.cfg.display_preauth_logs {
                    hooks.log(&format!("Failed to generate ID for challenge for incoming connection from endpoint {addr}."));
                }
                return Ok(Decision::RejectForce(w(R::Error).into_inner()));
            }
        }
        let init = self.cfg.challenge_init_len as usize;
        // ReloadChallengeOptions forces the secret length to 0 in Reply mode.
        let secret = match self.cfg.challenge_mode {
            ChallengeType::Reply => 0,
            ChallengeType::Md5 | ChallengeType::Sha1 => self.cfg.challenge_secret_len as usize,
        };
        let mut bytes = vec![0u8; init + secret];
        rng.fill_bytes(&mut bytes);
        self.challenge_issued += 1;
        if self.challenge_issued > self.cfg.issued_threshold {
            self.suppress_issued = true;
        }
        if !self.suppress_issued && self.cfg.display_preauth_logs {
            hooks.log(&format!("Requested challenge for incoming connection from endpoint {addr}."));
        }
        let mut out = w(R::Challenge);
        out.put_u8(self.cfg.challenge_mode as u8).put_i32(id);
        let valid = match self.cfg.challenge_mode {
            ChallengeType::Md5 => {
                use md5::Digest;
                out.put_bytes_with_length(&bytes[..init]).put_u16(secret as u16);
                out.put_bytes_with_length(&md5::Md5::digest(&bytes));
                bytes[init..].to_vec()
            }
            ChallengeType::Sha1 => {
                use sha1::Digest;
                out.put_bytes_with_length(&bytes[..init]).put_u16(secret as u16);
                out.put_bytes_with_length(&sha1::Sha1::digest(&bytes));
                bytes[init..].to_vec()
            }
            ChallengeType::Reply => {
                out.put_bytes_with_length(&bytes);
                bytes
            }
        };
        self.challenges.insert(key, ChallengeItem { added: Instant::now(), valid_response: valid });
        Ok(Decision::RejectForce(out.into_inner()))
    }

    /// `IncomingConnectionRateLimitClearer.OnFixedUpdate` (call every fixed tick with `dt` seconds).
    pub fn tick(&mut self, dt: f32, hooks: &dyn PreauthHooks) {
        let t = &mut self.timers;
        t.dict_cleanup += dt;
        t.ip_rate += dt;
        t.user_rate += dt;
        t.challenge += dt;
        t.delay_volume += dt;
        t.reject_supp += dt;
        t.issued_supp += dt;
        if t.ip_rate >= self.cfg.ip_ratelimit_window.max(1) as f32 {
            t.ip_rate = 0.0;
            self.ip_rate_limit.clear();
        }
        if t.user_rate >= self.cfg.userid_ratelimit_window.max(1) as f32 {
            t.user_rate = 0.0;
            self.user_rate_limit.clear();
        }
        if t.delay_volume > 5.5 {
            t.delay_volume = 0.0;
            self.delay_volume = 0;
        }
        if t.reject_supp > 10.0 {
            t.reject_supp = 0.0;
            if self.suppress_rejections {
                if self.rejected <= self.cfg.rejection_threshold {
                    self.suppress_rejections = false;
                }
                hooks.log(&format!("{} incoming connections have been rejected within the last 10 seconds.", self.rejected));
            }
            self.rejected = 0;
            self.pre_verify_signatures = true;
        }
        if t.issued_supp > 10.0 {
            t.issued_supp = 0.0;
            if self.suppress_issued {
                if self.challenge_issued <= self.cfg.issued_threshold {
                    self.suppress_issued = false;
                }
                hooks.log(&format!("{} challenges have been requested within the last 10 seconds.", self.challenge_issued));
            }
            self.challenge_issued = 0;
        }
        if t.challenge >= self.cfg.challenge_clean_period.max(1) as f32 {
            t.challenge = 0.0;
            let window = Duration::from_secs(self.cfg.challenge_time_window.max(1) as u64);
            self.challenges.retain(|_, c| c.added.elapsed() < window);
        }
        if t.dict_cleanup > 20.0 {
            t.dict_cleanup = 0.0;
            self.shared.user_ids.retain(|_, v| v.added.elapsed() < Duration::from_secs(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct H;
    impl PreauthHooks for H {
        fn query_ban(&self, _: Option<&str>, _: &str) -> (Option<BanDetails>, Option<BanDetails>) {
            (None, None)
        }
        fn is_whitelisted(&self, _: &str) -> bool {
            true
        }
        fn is_on_whitelist(&self, _: &str) -> bool {
            false
        }
        fn has_reserved_slot(&self, _: &str) -> bool {
            false
        }
        fn server_verified(&self) -> bool {
            false
        }
        fn ban_team_slots(&self) -> bool {
            false
        }
        fn ban_team_bypass_geo(&self) -> bool {
            false
        }
        fn log(&self, _: &str) {}
    }

    fn gate() -> Preauthenticator {
        Preauthenticator::new(PreauthConfig::default(), Default::default(), Default::default())
    }

    fn header(w: &mut NetDataWriter, rev: u8) {
        w.put_u8(0).put_u8(15).put_u8(0).put_u8(rev).put_bool(false);
    }

    #[test]
    fn version_mismatch() {
        let mut g = gate();
        let mut d = NetDataWriter::new();
        header(&mut d, 9);
        let ctx = RequestCtx { addr: "1.2.3.4:5".parse().unwrap(), data: d.data(), connected_peers: 0, pending_requests: 0 };
        match g.process(&ctx, &H) {
            Decision::RejectForce(v) => assert_eq!(v, vec![R::VersionMismatch as u8]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn offline_challenge_then_delay() {
        let mut g = gate();
        g.cfg.online_mode = false;
        let addr: SocketAddr = "1.2.3.4:5".parse().unwrap();
        let mut d = NetDataWriter::new();
        header(&mut d, 0);
        d.put_i32(0);
        let ctx = RequestCtx { addr, data: d.data(), connected_peers: 0, pending_requests: 0 };
        let Decision::RejectForce(ch) = g.process(&ctx, &H) else { panic!() };
        assert_eq!(ch[0], R::Challenge as u8);
        assert_eq!(ch[1], ChallengeType::Reply as u8);
        let id = i32::from_le_bytes(ch[2..6].try_into().unwrap());
        let mut rd = NetDataReader::new(&ch[6..]);
        let resp = rd.try_bytes_with_length().unwrap().to_vec();
        assert_eq!(resp.len(), 16);

        let mut d2 = NetDataWriter::new();
        header(&mut d2, 0);
        d2.put_i32(id).put_bytes_with_length(&resp);
        let ctx2 = RequestCtx { addr, data: d2.data(), connected_peers: 0, pending_requests: 0 };
        match g.process(&ctx2, &H) {
            Decision::Reject(v) => assert_eq!(v, vec![R::Delay as u8, 3]),
            other => panic!("{other:?}"),
        }
        g.delay_connections = false;
        // challenge consumed -> must request a new one
        let Decision::RejectForce(v) = g.process(&ctx2, &H) else { panic!() };
        assert_eq!(v, vec![R::InvalidChallengeKey as u8]);
    }

    /// A panic here ends the process in a release build, before anyone has authenticated.
    #[test]
    fn no_request_ends_the_process() {
        use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(1);
        let mut answers = std::collections::BTreeSet::new();
        for online_mode in [false, true] {
            let mut g = gate();
            g.cfg.use_challenge = false;
            g.cfg.online_mode = online_mode;
            g.delay_connections = false;
            for step in 0..50_000 {
                let mut d = NetDataWriter::new();
                header(&mut d, 0);
                d.put_i32(0);
                // The fields of a real request, any of which may be missing or nonsense.
                for field in [0, 1, 2, 3, 4, 3] {
                    match if rng.gen_bool(0.9) { field } else { rng.gen_range(0..6) } {
                        0 => d.put_str(["7@steam", "a@discord", "", "@", "🦩@northwood", "x"].choose(&mut rng).unwrap()),
                        1 => d.put_i64(*[i64::MAX, i64::MIN, 0, 1 << 40].choose(&mut rng).unwrap()),
                        2 => d.put_u8(rng.gen()),
                        3 => d.put_bytes_with_length(&vec![rng.gen(); rng.gen_range(0..90)]),
                        4 => d.put_str(["BR", "", "é"].choose(&mut rng).unwrap()),
                        _ => d.put_u16(rng.gen()),
                    };
                }
                let mut data = d.data().to_vec();
                if rng.gen_bool(0.3) {
                    data.truncate(rng.gen_range(0..=data.len()));
                } else if rng.gen_bool(0.3) {
                    let at = rng.gen_range(0..data.len());
                    data[at] = rng.gen();
                }
                let addr = SocketAddr::from(([192, 0, 2, rng.gen()], 5));
                let request = RequestCtx { addr, data: &data, connected_peers: step % 40, pending_requests: step % 7 };
                match g.process(&request, &H) {
                    Decision::RejectForce(v) | Decision::Reject(v) => answers.insert(v[0]),
                    _ => answers.insert(255),
                };
                g.tick(0.05, &H);
            }
        }
        assert!(answers.len() > 6 && answers.contains(&255), "{answers:?}");
    }

    #[test]
    fn invalid_utf8_maps_to_error_like_csharp_catch() {
        let mut g = gate();
        g.cfg.use_challenge = false;
        g.delay_connections = false;
        let mut d = NetDataWriter::new();
        header(&mut d, 0);
        d.put_i32(0).put_u16(3).put_raw(&[0xC3, 0x28]); // user id with invalid UTF-8
        let ctx = RequestCtx { addr: "1.2.3.4:5".parse().unwrap(), data: d.data(), connected_peers: 0, pending_requests: 0 };
        match g.process(&ctx, &H) {
            Decision::RejectForce(v) => assert_eq!(v, vec![R::Error as u8]),
            other => panic!("{other:?}"),
        }
    }
}
