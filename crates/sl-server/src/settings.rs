//! Values the server loop needs, resolved from config_gameplay.txt / hoster_policy.txt via
//! sl-config (`ConfigFile.ReloadGameConfigs`, `CustomNetworkManager.CacheConfigsBeforeServerStartup`).
use crate::args::Args;
use crate::shared::Shared;
use sl_auth::preauth::{GeoblockingMode as AuthGeo, PreauthConfig};
use sl_auth::rejection::ChallengeType;
use sl_config::{ConfigPaths, GameConfig, GeoblockingMode, YamlConfig};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::{collections::HashSet, path::{Path, PathBuf}};
use tracing::{error, info, warn};

pub struct Settings {
    pub app_folder: PathBuf,
    pub config_dir: PathBuf,
    pub roles: YamlConfig,
    pub sharing: YamlConfig,
    pub groups: YamlConfig,
    pub members: YamlConfig,
    ban_dir: PathBuf,
    mute_path: PathBuf,
    /// UserIDWhitelist.txt and UserIDReservedSlots.txt.
    whitelist_path: PathBuf,
    reserved_path: PathBuf,
    pub ticket_path: PathBuf,
    pub game: GameConfig,
    pub server_tickrate: i16,
    pub idle_enabled: bool,
    pub idle_time: u32,
    pub idle_preauth_time: u32,
    pub idle_tickrate: i16,
    pub disconnect_drop: bool,
    /// `CustomNetworkManager.MaxPlayers`.
    pub max_connections: usize,
    pub ipv4_bind: Ipv4Addr,
    pub ipv6_bind: Ipv6Addr,
    pub server_name: String,
    pub preauth: PreauthConfig,
}

impl Settings {
    pub fn load(args: &Args, port: u16) -> Self {
        Self::read(args, port, false).expect("startup uses fallback configurations")
    }

    pub fn reload(args: &Args, port: u16) -> std::io::Result<Self> {
        Self::read(args, port, true)
    }

    fn read(args: &Args, port: u16, strict: bool) -> std::io::Result<Self> {
        let disable = args.disable_config_validation;
        let mut paths = ConfigPaths::new(port);
        let policy = paths.load_hoster_policy(disable);
        let policy = if strict { policy? } else { policy.unwrap_or_else(|e| {
            error!("Failed to load hoster_policy.txt: {e}");
            YamlConfig::default()
        }) };
        if let Some(p) = &args.app_data_path {
            paths.set_app_folder(&p.to_string_lossy());
        }
        if let Some(p) = &args.config_path {
            paths.set_config_folder(&p.to_string_lossy());
        }
        let game = match GameConfig::load(&paths, &policy, disable) {
            Ok(game) => game,
            Err(e) if strict => return Err(e),
            Err(e) => {
                error!("Error during loading config file: {e}. Using defaults.");
                GameConfig::from_yaml(&YamlConfig::default(), &policy, 0)
            }
        };
        let config = |name: &str, file: std::io::Result<YamlConfig>, optional: bool| {
            match file {
                Ok(data) => Ok(data),
                Err(e) if optional && e.kind() == std::io::ErrorKind::NotFound => Ok(YamlConfig::default()),
                Err(e) if strict => Err(e),
                Err(e) => {
                    warn!("Failed to load {name}: {e}. Using defaults.");
                    Ok(YamlConfig::default())
                }
            }
        };
        let roles = config("config_remoteadmin", paths.load_config("config_remoteadmin", disable), false)?;
        let sharing = config("config_sharing", paths.load_config("config_sharing", disable), true)?;
        let load_shared = |key: &str, file: &str| {
            let share = sharing.get_string(key, "");
            if share == "disable" {
                return Ok(YamlConfig::default());
            }
            config(file, paths.config_path_in(file, &share)
                .and_then(|p| YamlConfig::load(p, disable)), share.is_empty())
        };
        let groups = load_shared("groups", "shared_groups")?;
        let members = load_shared("groups_members", "shared_groups_members")?;
        let shared_folder = |key: &str| {
            let share = sharing.get_string(key, "");
            paths.get_app_folder(false, true, if share == "disable" { "" } else { &share })
        };
        let ban_dir = shared_folder("bans");
        let mute_path = shared_folder("mutes").join("mutes.txt");
        let whitelist_path = shared_folder("whitelist").join("UserIDWhitelist.txt");
        let reserved_path = shared_folder("reserved_slots").join("UserIDReservedSlots.txt");
        let ticket_path = shared_folder("gameplay_database").join("ScpTickets.txt");

        // ServerStatic.ServerTickrate setter.
        let server_tickrate = if game.server_tickrate < -1 || game.server_tickrate == 0 { 60 } else { game.server_tickrate };
        if game.players_limit > 0 && game.max_players + game.reserved_slots > game.players_limit {
            warn!("You have exceeded players limit set by your hosting provider. Max players value set to {}", game.players_limit);
        }

        let preauth = PreauthConfig {
            online_mode: game.online_mode,
            use_challenge: game.preauth_challenge,
            challenge_mode: match game.preauth_challenge_mode.as_str() {
                "md5" => ChallengeType::Md5,
                "sha1" => ChallengeType::Sha1,
                _ => ChallengeType::Reply,
            },
            challenge_init_len: game.preauth_challenge_base_length,
            challenge_secret_len: game.challenge_secret_len(),
            ip_rate_limiting: game.enable_ip_ratelimit,
            user_rate_limiting: game.enable_userid_ratelimit,
            use_global_bans: game.use_global_bans,
            geoblocking: match game.geoblocking_mode {
                GeoblockingMode::None => AuthGeo::None,
                GeoblockingMode::Whitelist => AuthGeo::Whitelist,
                GeoblockingMode::Blacklist => AuthGeo::Blacklist,
            },
            geoblock_ignore_whitelisted: game.geoblocking_ignore_whitelisted,
            geoblocking_list: game.geoblocking_list.iter().cloned().collect(),
            display_preauth_logs: game.display_preauth_logs,
            delay_time: game.connections_delay_time,
            ip_passthrough_enabled: game.enable_proxy_ip_passthrough && !game.trusted_proxies_ip_addresses.is_empty(),
            trusted_proxies: game.trusted_proxies_ip_addresses.iter().copied().collect(),
            use_reserved_slots: game.use_reserved_slots,
            slots: game.max_players.max(0) as usize,
            reserved_slots: game.reserved_slots.max(0) as usize,
            rejection_threshold: game.rejection_suppression_threshold,
            issued_threshold: game.challenge_issuance_suppression_threshold,
            ip_ratelimit_window: game.ip_ratelimit_window,
            userid_ratelimit_window: game.userid_ratelimit_window,
            challenge_time_window: game.preauth_challenge_time_window,
            challenge_clean_period: game.preauth_challenge_clean_period,
            ..PreauthConfig::default()
        };

        // Hoster policy overrides the bind addresses (CreateLobby).
        let bind = |policy_key: &str, cfg: &str| {
            let p = policy.get_string(policy_key, "none");
            if p != "none" { p } else { cfg.to_string() }
        };
        let ipv4_bind = bind("ipv4_bind_ip", &game.ipv4_bind_ip).parse().unwrap_or_else(|_| {
            error!("Invalid ipv4_bind_ip, using 0.0.0.0");
            Ipv4Addr::UNSPECIFIED
        });
        let ipv6_bind = bind("ipv6_bind_ip", &game.ipv6_bind_ip).parse().unwrap_or_else(|_| {
            error!("Invalid ipv6_bind_ip, using ::");
            Ipv6Addr::UNSPECIFIED
        });

        Ok(Self {
            app_folder: paths.get_app_folder(false, false, ""),
            config_dir: paths.get_app_folder(false, true, ""),
            server_tickrate,
            idle_enabled: game.idle_mode_enabled,
            idle_time: game.idle_mode_time,
            idle_preauth_time: game.idle_mode_preauth_time,
            idle_tickrate: game.idle_mode_tickrate,
            disconnect_drop: game.disconnect_drop,
            max_connections: game.max_connections.max(0) as usize,
            ipv4_bind,
            ipv6_bind,
            server_name: game.server_name.clone(),
            preauth,
            roles,
            sharing,
            groups,
            members,
            ban_dir,
            mute_path,
            whitelist_path,
            reserved_path,
            ticket_path,
            game,
        })
    }

    /// Whitelist / reserved slots into the shared preauth state.
    pub fn apply_lists(&self, shared: &Shared) {
        use std::sync::atomic::Ordering;
        match sl_auth::bans::BanHandler::open(&self.ban_dir) {
            Ok(store) => { let _ = shared.bans.set(store); }
            Err(e) => error!("Cannot initialize bans in {}: {e}", self.ban_dir.display()),
        }
        *shared.mute_path.write() = Some(self.mute_path.clone());
        match std::fs::read_to_string(&self.mute_path) {
            Ok(data) => *shared.mutes.write() = data.trim_start_matches('\u{feff}').lines()
                .map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => shared.mutes.write().clear(),
            Err(e) => warn!("Cannot reload mutes: {e}"),
        }
        shared.ban_team_slots.store(self.roles.get_bool("enable_banteam_reserved_slots", true), Ordering::Relaxed);
        shared.ban_team_bypass_geo.store(self.roles.get_bool("enable_banteam_bypass_geoblocking", true), Ordering::Relaxed);
        // custom_whitelist only changes what the server list shows.
        shared.whitelist_enabled.store(self.game.enable_whitelist, Ordering::Relaxed);
        shared.online_mode.store(self.preauth.online_mode, Ordering::Relaxed);
        for (path, users, loaded) in [
            (&self.whitelist_path, &shared.whitelist, "Whitelist has been loaded."),
            (&self.reserved_path, &shared.reserved_slots, "Reserved slots list has been loaded."),
        ] {
            match read_users(path) {
                Ok(list) => {
                    if list.is_some() {
                        info!("{loaded}");
                    }
                    *users.write() = list.unwrap_or_default();
                }
                Err(e) => error!("Cannot read {}: {e}", path.display()),
            }
        }
    }
}

/// WhiteList.Reload and ReservedSlot.Reload: a missing file is created with
/// its instructions.
fn read_users(path: &Path) -> std::io::Result<Option<HashSet<String>>> {
    const HEADER: &str = "#Put one UserID (eg. 76561198071934271@steam or 274613382353518592@discord) per line. Lines prefixed with \"#\" are ignored.";
    if !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, HEADER)?;
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)?;
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    Ok(Some(lines.filter(|l| !l.starts_with('#') && l.contains('@')).map(str::to_owned).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn whitelist_and_reserved_slots_follow_their_files() {
        use crate::shared::{Hooks, Shared};
        use sl_auth::preauth::PreauthHooks;
        let dir = std::env::temp_dir().join(format!("sl-lists-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let args = Args {
            app_data_path: Some(dir.clone()),
            config_path: Some(dir.clone()),
            disable_config_validation: true,
            ..Default::default()
        };
        fs::write(dir.join("config_sharing.txt"), "groups: disable\ngroups_members: disable\nwhitelist: shared\n").unwrap();
        fs::write(dir.join("config_gameplay.txt"), "custom_whitelist: true\n").unwrap();
        fs::write(dir.join("config_remoteadmin.txt"), "").unwrap();
        let shared = Shared::new(crate::idle::IdleMode::new(false, 0, 0, 1));
        let hooks = Hooks(shared.clone());
        let load = || Settings::reload(&args, 7777).unwrap().apply_lists(&shared);
        load();
        let whitelist = dir.join("config/shared/UserIDWhitelist.txt");
        assert!(fs::read_to_string(&whitelist).unwrap().starts_with("#Put one UserID"));
        assert!(hooks.is_whitelisted("a@steam"), "custom_whitelist doesn't reject anyone");
        fs::write(dir.join("config_gameplay.txt"), "enable_whitelist: true\n").unwrap();
        fs::write(&whitelist, "\u{feff}# c@steam\n  a@steam \nplain\n").unwrap();
        fs::write(dir.join("UserIDReservedSlots.txt"), "b@steam\n").unwrap();
        load();
        assert!(hooks.is_whitelisted("a@steam") && !hooks.is_whitelisted("c@steam") && !hooks.is_on_whitelist("plain"));
        assert!(hooks.has_reserved_slot(" b@steam") && !hooks.has_reserved_slot("a@steam"));
        shared.online_mode.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(hooks.has_reserved_slot("a@steam"), "offline servers don't check the list");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn reload_reads_the_config_override_and_fails_before_applying_a_bad_file() {
        let dir = std::env::temp_dir().join(format!("sl-reload-{}",std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let args = Args {
            app_data_path: Some(dir.clone()),
            config_path: Some(dir.clone()),
            disable_config_validation: true,
            ..Default::default()
        };
        let roles=dir.join("config_remoteadmin.txt");
        let gameplay=dir.join("config_gameplay.txt");
        let sharing=dir.join("config_sharing.txt");
        fs::write(&sharing,"groups: disable\ngroups_members: disable\n").unwrap();
        fs::write(&gameplay,"friendly_fire: true\n").unwrap();
        fs::write(&roles,"Roles: [owner]\n").unwrap();
        let config = Settings::reload(&args,7777).unwrap();
        assert!(config.game.friendly_fire);
        assert_eq!(config.roles.get_string_list("Roles"),["owner"]);
        fs::write(&roles,"Roles: [admin]\n").unwrap();
        assert_eq!(Settings::reload(&args,7777).unwrap().roles.get_string_list("Roles"),["admin"]);
        fs::write(&gameplay,[255u8]).unwrap();
        assert!(Settings::reload(&args,7777).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
