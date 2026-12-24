//! Effective gameplay, transport and startup settings from ConfigFile and ServerInitializer.

use crate::{ConfigPaths, YamlConfig};
use std::{collections::HashSet, io, net::IpAddr};
use tracing::warn;

/// Misc.RelativeTimeToSeconds. Bare numbers use default_factor (normally 1).
/// Uppercase M denotes a 30-day month and lowercase m denotes minutes.
pub fn relative_time_to_seconds(time: &str, default_factor: i32) -> Option<i64> {
    if let Ok(n) = time.trim().parse::<i64>() {
        return Some(n.wrapping_mul(default_factor.into()));
    }
    let suffix = time.chars().next_back()?;
    let factor = match suffix {
        'S' | 's' => 1,
        'm' => 60,
        'H' | 'h' => 3600,
        'D' | 'd' => 86400,
        'M' => 2592000,
        'Y' | 'y' => 31536000,
        _ => return None,
    };
    Some(
        time.strip_suffix(suffix)?
            .trim()
            .parse::<i64>()
            .ok()?
            .wrapping_mul(factor),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeoblockingMode {
    None,
    Whitelist,
    Blacklist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendlyFireAction {
    Noop,
    Kill,
    Kick,
    Ban,
}

#[derive(Debug, Clone)]
pub struct FriendlyFireDetector {
    pub enabled: bool,
    pub action: FriendlyFireAction,
    /// The explosion-after-disconnect detector has no thresholds or kill message.
    pub kills: Option<u32>,
    pub damage: Option<u32>,
    pub ban_time: i64,
    pub bankick_reason: String,
    pub kill_reason: Option<String>,
    pub adminchat_message: Option<String>,
    pub broadcast_message: Option<String>,
    pub webhook_report: bool,
}

impl FriendlyFireDetector {
    fn read(
        config: &YamlConfig,
        name: &str,
        thresholds: Option<(u32, u32)>,
        ban_time: i64,
    ) -> Self {
        let key = |suffix: &str| format!("ff_detector_{name}_{suffix}");
        let action = match config
            .get_string(&key("action"), "ban")
            .to_ascii_lowercase()
            .as_str()
        {
            "kill" if thresholds.is_some() => FriendlyFireAction::Kill,
            "kick" if thresholds.is_some() => FriendlyFireAction::Kick,
            "ban" => FriendlyFireAction::Ban,
            _ => FriendlyFireAction::Noop,
        };
        Self {
            enabled: config.get_bool(&key("enabled"), true),
            action,
            kills: thresholds.map(|(kills, _)| config.get_uint(&key("kills"), kills)),
            damage: thresholds.map(|(_, damage)| config.get_uint(&key("damage"), damage)),
            ban_time,
            bankick_reason: config.get_string(
                &key("bankick_reason"),
                "You have been automatically banned for teamkilling.",
            ),
            kill_reason: thresholds.map(|_| {
                config.get_string(
                    &key("kill_reason"),
                    "You have been automatically killed for teamkilling.",
                )
            }),
            adminchat_message: config.get_bool(&key("adminchat_enable"), false).then(|| {
                let detector = name.replace('_', " ");
                config.get_string(
                    &key("adminchat_message"),
                    &format!("%nick has been banned for teamkilling ({detector} detector)."),
                )
            }),
            broadcast_message: config.get_bool(&key("broadcast_enable"), false).then(|| {
                config.get_string(
                    &key("broadcast_message"),
                    "%nick has been automatically banned for teamkilling.",
                )
            }),
            webhook_report: config.get_bool(&key("webhook_report"), true),
        }
    }
}

fn ban_times(config: &YamlConfig) -> [i64; 5] {
    // The original wraps all five conversions in one try/catch.
    let parse = |name: &str, default: &str| {
        relative_time_to_seconds(
            &config.get_string(&format!("ff_detector_{name}_ban_time"), default),
            1,
        )
    };
    let times = || {
        Some([
            parse("round", "24h")?,
            parse("life", "24h")?,
            parse("window", "16h")?,
            parse("spawn", "48h")?,
            parse("explosion_after_disconnecting", "48h")?,
        ])
    };
    times().unwrap_or_else(|| {
        warn!("Invalid friendly fire ban time, resetting all detectors to defaults");
        [86400, 86400, 57600, 172800, 172800]
    })
}

fn tickrate(config: &YamlConfig, key: &str, default: i16) -> i16 {
    match config.get_short(key, default) {
        value if value < -1 || value == 0 => default,
        value => value,
    }
}

/// The configured public slots and Mirror's connection ceiling are distinct.
/// Enum.TryParse of Scp914Mode, DroppedAndHeld when invalid.
fn parse_scp914_mode(text: &str) -> i32 {
    let text = text.trim();
    if let Ok(value) = text.parse() {
        return value;
    }
    text.split(',')
        .map(|name| match name.trim() {
            "Dropped" => Some(1),
            "Inventory" => Some(2),
            "Held" => Some(6),
            "DroppedAndPlayerTeleport" => Some(5),
            "DroppedAndInventory" => Some(3),
            "DroppedAndHeld" => Some(7),
            _ => None,
        })
        .try_fold(0, |mode, flag| Some(mode | flag?))
        .unwrap_or(7)
}

#[test]
fn scp914_mode_parses_names_flags_and_numbers() {
    for (text, mode) in [("default", 7), ("Dropped", 1), ("DroppedAndPlayerTeleport", 5), ("Dropped, Inventory", 3), ("2", 2)] {
        assert_eq!(parse_scp914_mode(text), mode, "{text}");
    }
}

/// Avoid logging this struct as it includes query credentials and webhook URLs.
#[derive(Clone)]
pub struct GameConfig {
    /// The gameplay config lines and the folder they came from.
    pub raw: std::sync::Arc<[String]>,
    pub folder: std::path::PathBuf,
    /// EncryptedChannelManager.CryptographyDebug.
    pub crypto_debug: bool,
    pub server_tickrate: i16,
    pub idle_mode_enabled: bool,
    pub idle_mode_time: u32,
    pub idle_mode_preauth_time: u32,
    pub idle_mode_tickrate: i16,
    pub server_list_port_override: u16,
    pub team_respawn_queue: String,
    pub late_join_time: f32,
    pub stamina_balance_use: f32,
    pub stamina_balance_immunity: f32,
    pub stamina_balance_regen_cd: f32,
    pub stamina_balance_regen_speed: f32,
    pub allow_scp_overflow: bool,
    pub map_seed: i32,
    pub lobby_waiting_time: i16,
    /// `RoundSummary.KeepRoundOnOne` is its negation.
    pub end_round_on_one_player: bool,
    /// Seconds from the round summary to the restart, clamped to 5..=1000 by RoundSummary.
    pub auto_round_restart_time: i32,
    /// `RoundRestart.ServerRestartRound`: reboot the process after this many rounds (0 = never).
    pub restart_after_rounds: i32,
    pub disable_decontamination: bool,
    pub category_limits: [i8; 10],
    pub ammo_limits: [u16; 5],
    /// Scp914Mode flags of `914_mode`: Dropped 1, Inventory 2, Held 6.
    pub scp914_mode: i32,
    pub friendly_fire: bool,
    /// AttackerDamageHandler._ffMultiplier source, used only while friendly fire is on.
    pub friendly_fire_multiplier: f32,
    pub spawn_protect_enabled: bool,
    pub spawn_protect_can_shoot: bool,
    pub spawn_protect_prevent_all: bool,
    pub spawn_protect_time: f32,
    /// Team ids; empty means FoundationForces and ChaosInsurgency.
    pub spawn_protect_team: Vec<i32>,
    pub keep_items_after_escaping: bool,
    pub enable_whitelist: bool,
    pub custom_whitelist: bool,
    pub whitelist_enabled: bool,
    pub server_access_restriction: bool,
    pub transparently_modded_server: bool,
    pub ratelimit_kick: bool,
    pub enforce_same_ip: bool,
    pub no_enforcement_for_local_ip_addresses: bool,
    pub online_mode: bool,
    pub authentication_timeout: u32,
    pub same_account_joining: bool,
    pub enable_crypto_debug: bool,
    pub cuffed_escapee_change_team: bool,
    pub enable_sync_command_binding: bool,
    pub pd_refresh_exit: bool,
    /// PocketDimensionGenerator.RandomizeTeleports.
    pub pd_exit_count: i32,
    /// NTF and Chaos primary waves followed by the two mini-waves.
    pub wave_enabled: [bool; 4],
    pub wave_size: [f32; 2],
    pub dms_enabled: bool,
    pub dms_activation_time: f32,
    pub auto_warhead_start_minutes: f32,
    pub auto_warhead_lock: bool,
    pub open_doors_on_countdown: bool,
    pub isolate_zones_on_countdown: bool,
    pub warhead_cooldown: i32,
    pub warhead_tminus_start_duration: i32,
    pub auto_warhead_broadcast_enabled: bool,
    pub auto_warhead_broadcast_message: String,
    pub auto_warhead_broadcast_time: u16,
    pub auto_warhead_detonate_broadcast: String,
    pub auto_warhead_detonate_broadcast_time: u16,
    pub lock_gates_on_countdown: bool,
    pub auto_decon_broadcast_enabled: bool,
    pub auto_decon_broadcast_message: String,
    pub auto_decon_broadcast_time: u16,
    pub constantly_check_afk: bool,
    /// DoorCrusherExtension.CrushSettingsKey.
    pub crush_players: bool,
    /// SinkholeSpawnpoint.MaximumSpawnChance in percent.
    pub sinkhole_spawn_chance: f32,
    pub afk_time: f32,
    pub afk_kick_message: String,
    pub display_preauth_logs: bool,
    pub connections_delay_time: u8,
    pub enable_ip_ratelimit: bool,
    pub enable_userid_ratelimit: bool,
    pub geoblocking_ignore_whitelisted: bool,
    pub rejection_suppression_threshold: u32,
    pub challenge_issuance_suppression_threshold: u32,
    pub geoblocking_mode: GeoblockingMode,
    pub geoblocking_list: HashSet<String>,
    pub enable_proxy_ip_passthrough: bool,
    pub trusted_proxies_ip_addresses: HashSet<IpAddr>,
    pub use_reserved_slots: bool,
    pub report_discord_webhook_url: String,
    pub report_username: String,
    pub report_avatar_url: String,
    pub report_color: i32,
    pub report_server_name: String,
    pub report_header: String,
    pub report_content: String,
    pub report_send_using_discord_webhook: bool,
    pub allow_disarmed_interaction: bool,
    pub ff_detector_round: FriendlyFireDetector,
    pub ff_detector_life: FriendlyFireDetector,
    pub ff_detector_window: FriendlyFireDetector,
    pub ff_detector_spawn: FriendlyFireDetector,
    pub ff_detector_explosion_after_disconnecting: FriendlyFireDetector,
    pub ff_detector_global_broadcast_seconds: u16,
    pub ff_detector_global_adminchat_seconds: u16,
    pub ff_detector_window_seconds: u32,
    pub ff_detector_spawn_window_seconds: u32,
    pub ff_detector_class_d_can_damage_class_d: bool,
    pub ff_detector_webhook_url: String,
    pub preauth_challenge: bool,
    pub preauth_challenge_base_length: u16,
    pub preauth_challenge_secret_length: u16,
    pub preauth_challenge_mode: String,
    pub ip_ratelimit_window: u16,
    pub userid_ratelimit_window: u16,
    pub preauth_challenge_time_window: u16,
    pub preauth_challenge_clean_period: u16,
    pub global_mutes_voicechat: bool,
    pub global_mutes_intercom: bool,
    pub intercom_cooldown: f32,
    pub intercom_max_speech_time: f32,
    pub use_global_bans: bool,
    pub gban_ban_ip: bool,
    pub save_metrics: bool,
    pub player_info_range: f32,
    pub nickname_filter: String,
    pub nickname_filter_replacement: String,
    pub ip_banning: bool,
    pub ban_nickname_maxlength: usize,
    pub ban_nickname_trimunicode: bool,
    pub broadcast_kicks: bool,
    pub broadcast_bans: bool,
    pub broadcast_kick_text: String,
    pub broadcast_ban_text: String,
    pub broadcast_kick_duration: u16,
    pub broadcast_ban_duration: u16,
    pub max_players: i32,
    pub reserved_slots: i32,
    pub disconnect_drop: bool,
    pub players_limit: i32,
    pub max_connections: i32,
    pub delay_volume_threshold: u8,
    pub server_name: String,
    /// `PlayerList.Title` and `RefreshRate`.
    pub player_list_title: String,
    pub player_list_title_rate: f32,
    pub server_ip: String,
    pub ipv4_bind_ip: String,
    pub ipv6_bind_ip: String,
    pub forward_ports: bool,
    pub use_native_sockets: bool,
    pub disable_global_badges: bool,
    pub hide_staff_badges_by_default: bool,
    pub hide_management_badges_by_default: bool,
    pub hide_patreon_badges_by_default: bool,
    pub hide_global_badges: bool,
    pub disable_ban_bypass: bool,
    pub contact_email: String,
    pub serverinfo_pastebin_id: String,
    pub enable_query: bool,
    pub query_port_shift: i32,
    pub query_bind_ip1: String,
    pub query_bind_ip2: String,
    pub query_administrator_password: String,
    pub query_socket_ip1_dualmode: bool,
    pub query_socket_ip1_linger: bool,
    pub query_socket_ip2_dualmode: bool,
    pub query_socket_ip2_linger: bool,
    pub query_clients_limit: i32,
    pub query_rx_buffer_size: u16,
    pub query_maximum_time_difference: i32,
    pub query_kick_power: u8,
    pub query_permissions: u64,
    pub query_timeout_time: u16,
    pub ratelimit_player_interact_threshold: u32,
    pub ratelimit_player_interact_window: u32,
    pub ratelimit_commands_threshold: u32,
    pub ratelimit_commands_window: u32,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self::from_yaml(&YamlConfig::default(), &YamlConfig::default(), 0)
    }
}

impl GameConfig {
    /// Read the gameplay and sharing configs and count distinct reserved users.
    pub fn load(
        paths: &ConfigPaths,
        policy: &YamlConfig,
        disable_validation: bool,
    ) -> io::Result<Self> {
        let gameplay = paths.load_config("config_gameplay", disable_validation)?;
        let sharing = match paths.load_config("config_sharing", disable_validation) {
            Ok(config) => config,
            Err(e) if e.kind() == io::ErrorKind::NotFound => YamlConfig::default(),
            Err(e) => return Err(e),
        };
        let count = paths.reserved_user_count(&sharing.get_string("reserved_slots", ""))?;
        let folder = paths.get_app_folder(false, true, "");
        Ok(Self { folder, ..Self::from_yaml(&gameplay, policy, count) })
    }

    /// Reply challenges retain the configured length but use no secret.
    pub fn challenge_secret_len(&self) -> u16 {
        match self.preauth_challenge_mode.as_str() {
            "md5" | "sha1" => self.preauth_challenge_secret_length,
            _ => 0,
        }
    }

    /// ConfigFile.ServerConfig.TryGetString.
    pub fn raw_value(&self, key: &str) -> Option<String> {
        YamlConfig::from_lines(self.raw.iter().map(String::as_str)).try_get_string(key).map(str::to_owned)
    }

    pub fn from_yaml(config: &YamlConfig, policy: &YamlConfig, reserved_user_count: usize) -> Self {
        let enable_whitelist = config.get_bool("enable_whitelist", false);
        let custom_whitelist = config.get_bool("custom_whitelist", false);
        let online_mode = config.get_bool("online_mode", true);
        let (geoblocking_mode, countries) =
            match config.get_string("geoblocking_mode", "none").as_str() {
                "whitelist" => (
                    GeoblockingMode::Whitelist,
                    config.get_string_list("geoblocking_whitelist"),
                ),
                "blacklist" => (
                    GeoblockingMode::Blacklist,
                    config.get_string_list("geoblocking_blacklist"),
                ),
                _ => (GeoblockingMode::None, vec![]),
            };
        let geoblocking_list = countries
            .into_iter()
            .map(|code| code.to_uppercase())
            .collect();
        let mut trusted_proxies_ip_addresses = HashSet::new();
        if online_mode && config.get_bool("enable_proxy_ip_passthrough", false) {
            for address in config.get_string_list("trusted_proxies_ip_addresses") {
                match address.parse::<IpAddr>() {
                    Ok(ip) => {
                        trusted_proxies_ip_addresses.insert(ip);
                    }
                    Err(_) => warn!(address, "Ignoring invalid trusted proxy IP address"),
                }
            }
        }
        let report_discord_webhook_url = config.get_string("report_discord_webhook_url", "");
        let report_username = config.get_string("report_username", "Cheater Report");
        let report_send_using_discord_webhook = config
            .get_bool("report_send_using_discord_webhook", false)
            && !report_discord_webhook_url.trim().is_empty()
            && !report_username.trim().is_empty();
        let mut ff_detector_webhook_url = config.get_string("ff_detector_webhook_url", "none");
        if ff_detector_webhook_url == "none" {
            ff_detector_webhook_url.clone_from(&report_discord_webhook_url);
        }
        let [round, life, window, spawn, explosion] = ban_times(config);
        let preauth_challenge_mode = match config
            .get_string("preauth_challenge_mode", "reply")
            .to_ascii_lowercase()
            .as_str()
        {
            "md5" => "md5",
            "sha1" => "sha1",
            _ => "reply",
        }
        .to_owned();
        let max_players = config.get_int("max_players", 20);
        let reserved_slots = config
            .get_int("reserved_slots", reserved_user_count as i32)
            .max(0);
        let players_limit = policy.get_int("players_limit", -1);
        let mut capacity = max_players.wrapping_add(reserved_slots);
        if players_limit > 0 {
            capacity = capacity.min(players_limit);
        }
        let bind = |key: &str, default: &str| match policy.get_string(key, "none") {
            value if value == "none" => config.get_string(key, default),
            value => value,
        };
        let server_ip = match policy.get_string("server_ip", "none") {
            ip if ip != "none" => ip,
            _ if online_mode => config.get_string("server_ip", "auto"),
            _ => "127.0.0.1".to_owned(),
        };

        Self {
            raw: config.raw_data().into(),
            folder: Default::default(),
            crypto_debug: config.get_bool("enable_crypto_debug", false),
            server_tickrate: tickrate(config, "server_tickrate", 60),
            idle_mode_enabled: config.get_bool("idle_mode_enabled", true),
            idle_mode_time: config.get_uint("idle_mode_time", 5000),
            idle_mode_preauth_time: config.get_uint("idle_mode_preauth_time", 30000),
            idle_mode_tickrate: tickrate(config, "idle_mode_tickrate", 1),
            server_list_port_override: config.get_ushort("server_list_port_override", 0),
            team_respawn_queue: config.get_string("team_respawn_queue","4034134031441404134041434414"),
            late_join_time: config.get_float("late_join_time",0.),
            stamina_balance_use: config.get_float("stamina_balance_use", 0.05),
            stamina_balance_immunity: config.get_float("stamina_balance_immunity", 3.),
            stamina_balance_regen_cd: config.get_float("stamina_balance_regen_cd", 1.),
            stamina_balance_regen_speed: config.get_float("stamina_balance_regen_speed", 1.),
            allow_scp_overflow: config.get_bool("allow_scp_overflow",false),
            map_seed: config.get_int("map_seed", -1),
            lobby_waiting_time: config.get_short("lobby_waiting_time", 20),
            end_round_on_one_player: config.get_bool("end_round_on_one_player", false),
            auto_round_restart_time: config.get_int("auto_round_restart_time", 10),
            restart_after_rounds: config.get_int("restart_after_rounds", 0),
            disable_decontamination: config.get_bool("disable_decontamination", false),
            scp914_mode: parse_scp914_mode(&config.get_string("914_mode", "default")),
            category_limits: [
                127, config.get_sbyte("limit_category_keycard", 3),
                config.get_sbyte("limit_category_medical", 3), -1,
                config.get_sbyte("limit_category_firearm", 1),
                config.get_sbyte("limit_category_grenade", 2),
                config.get_sbyte("limit_category_scpitem", 2), -1, 127, -1,
            ],
            ammo_limits: [
                config.get_ushort("limit_ammo9x19", 40),
                config.get_ushort("limit_ammo556x45", 40),
                config.get_ushort("limit_ammo762x39", 40),
                config.get_ushort("limit_ammo44cal", 18),
                config.get_ushort("limit_ammo12gauge", 14),
            ],
            friendly_fire: config.get_bool("friendly_fire", false),
            friendly_fire_multiplier: config.get_float("friendly_fire_multiplier", 0.4),
            spawn_protect_enabled: config.get_bool("spawn_protect_enabled", true),
            spawn_protect_can_shoot: config.get_bool("spawn_protect_can_shoot", false),
            spawn_protect_prevent_all: config.get_bool("spawn_protect_prevent_all", true),
            spawn_protect_time: config.get_float("spawn_protect_time", 12.),
            spawn_protect_team: config.get_int_list("spawn_protect_team").unwrap_or_default(),
            keep_items_after_escaping: config.get_bool("keep_items_after_escaping", true),
            enable_whitelist,
            custom_whitelist,
            whitelist_enabled: enable_whitelist || custom_whitelist,
            server_access_restriction: config.get_bool("server_access_restriction", false),
            transparently_modded_server: config.get_bool("transparently_modded_server", false),
            ratelimit_kick: config.get_bool("ratelimit_kick", true),
            enforce_same_ip: config.get_bool("enforce_same_ip", true),
            no_enforcement_for_local_ip_addresses: config
                .get_bool("no_enforcement_for_local_ip_addresses", true),
            online_mode,
            authentication_timeout: config.get_uint("authentication_timeout", 45),
            same_account_joining: config.get_bool("same_account_joining", false),
            enable_crypto_debug: config.get_bool("enable_crypto_debug", false),
            cuffed_escapee_change_team: config.get_bool("cuffed_escapee_change_team", true),
            enable_sync_command_binding: config.get_bool("enable_sync_command_binding", false),
            pd_refresh_exit: config.get_bool("pd_refresh_exit", false),
            pd_exit_count: config.get_int("pd_exit_count", 2),
            wave_enabled: [
                config.get_bool("ntfspawnwave_enabled", true),
                config.get_bool("chaosspawnwave_enabled", true),
                config.get_bool("ntfminiwave_enabled", true),
                config.get_bool("chaosminiwave_enabled", true),
            ],
            wave_size: [
                config.get_float("ntfspawnwave_size_percentage", 0.65),
                config.get_float("chaosspawnwave_size_percentage", 0.65),
            ],
            dms_enabled: config.get_bool("dms_enabled", true),
            dms_activation_time: config.get_float("dms_activation_time", 240.),
            auto_warhead_start_minutes: config.get_float("auto_warhead_start_minutes", 0.),
            auto_warhead_lock: config.get_bool("auto_warhead_lock", false),
            open_doors_on_countdown: config.get_bool("open_doors_on_countdown", true),
            isolate_zones_on_countdown: config.get_bool("isolate_zones_on_countdown", false),
            warhead_cooldown: config.get_int("warhead_cooldown", 40),
            warhead_tminus_start_duration: config.get_int("warhead_tminus_start_duration", 90),
            auto_warhead_broadcast_enabled: config.get_bool("auto_warhead_broadcast_enabled", true),
            auto_warhead_broadcast_message: config.get_string(
                "auto_warhead_broadcast_message",
                "The Alpha Warhead is being detonated",
            ),
            auto_warhead_broadcast_time: config.get_ushort("auto_warhead_broadcast_time", 10),
            auto_warhead_detonate_broadcast: config.get_string(
                "auto_warhead_detonate_broadcast",
                "The Alpha Warhead has been detonated",
            ),
            auto_warhead_detonate_broadcast_time: config
                .get_ushort("auto_warhead_detonate_broadcast_time", 10),
            lock_gates_on_countdown: config.get_bool("lock_gates_on_countdown", true),
            auto_decon_broadcast_enabled: config.get_bool("auto_decon_broadcast_enabled", false),
            auto_decon_broadcast_message: config.get_string(
                "auto_decon_broadcast_message",
                "Light Containment Zone is being decontaminated",
            ),
            auto_decon_broadcast_time: config.get_ushort("auto_decon_broadcast_time", 10),
            constantly_check_afk: config.get_bool("constantly_check_afk", false),
            crush_players: config.get_bool("crush_players", true),
            sinkhole_spawn_chance: config.get_float("sinkhole_spawn_chance", 0.),
            afk_time: config.get_float("afk_time", 90.),
            afk_kick_message: config.get_string("afk_kick_message", "AFK"),
            display_preauth_logs: config.get_bool("display_preauth_logs", true),
            connections_delay_time: config.get_byte("connections_delay_time", 5),
            enable_ip_ratelimit: config.get_bool("enable_ip_ratelimit", true),
            enable_userid_ratelimit: config.get_bool("enable_userid_ratelimit", true),
            geoblocking_ignore_whitelisted: config.get_bool("geoblocking_ignore_whitelisted", true),
            rejection_suppression_threshold: config.get_uint("rejection_suppression_threshold", 60),
            challenge_issuance_suppression_threshold: config
                .get_uint("challenge_issuance_suppression_threshold", 50),
            geoblocking_mode,
            geoblocking_list,
            enable_proxy_ip_passthrough: !trusted_proxies_ip_addresses.is_empty(),
            trusted_proxies_ip_addresses,
            use_reserved_slots: config.get_bool("use_reserved_slots", true),
            report_discord_webhook_url,
            report_username,
            report_avatar_url: config.get_string("report_avatar_url", ""),
            report_color: config.get_int("report_color", 14423100),
            report_server_name: config.get_string("report_server_name", "My SCP:SL Server"),
            report_header: config.get_string("report_header", "Player Report"),
            report_content: config.get_string("report_content", "Player has just been reported."),
            report_send_using_discord_webhook,
            allow_disarmed_interaction: config.get_bool("allow_disarmed_interaction", false),
            ff_detector_round: FriendlyFireDetector::read(config, "round", Some((6, 500)), round),
            ff_detector_life: FriendlyFireDetector::read(config, "life", Some((4, 300)), life),
            ff_detector_window: FriendlyFireDetector::read(
                config,
                "window",
                Some((3, 250)),
                window,
            ),
            ff_detector_spawn: FriendlyFireDetector::read(config, "spawn", Some((2, 180)), spawn),
            ff_detector_explosion_after_disconnecting: FriendlyFireDetector::read(
                config,
                "explosion_after_disconnecting",
                None,
                explosion,
            ),
            ff_detector_global_broadcast_seconds: config
                .get_ushort("ff_detector_global_broadcast_seconds", 5),
            ff_detector_global_adminchat_seconds: config
                .get_ushort("ff_detector_global_adminchat_seconds", 6),
            ff_detector_window_seconds: config.get_uint("ff_detector_window_seconds", 180),
            ff_detector_spawn_window_seconds: config
                .get_uint("ff_detector_spawn_window_seconds", 120),
            ff_detector_class_d_can_damage_class_d: config
                .get_bool("ff_detector_classD_can_damage_classD", false),
            ff_detector_webhook_url,
            preauth_challenge: config.get_bool("preauth_challenge", true),
            preauth_challenge_base_length: config.get_ushort("preauth_challenge_base_length", 16),
            preauth_challenge_secret_length: config
                .get_ushort("preauth_challenge_secret_length", 5),
            preauth_challenge_mode,
            ip_ratelimit_window: config.get_ushort("ip_ratelimit_window", 3),
            userid_ratelimit_window: config.get_ushort("userid_ratelimit_window", 5),
            preauth_challenge_time_window: config.get_ushort("preauth_challenge_time_window", 8),
            preauth_challenge_clean_period: config.get_ushort("preauth_challenge_clean_period", 4),
            global_mutes_voicechat: config.get_bool("global_mutes_voicechat", true),
            global_mutes_intercom: config.get_bool("global_mutes_intercom", true),
            intercom_cooldown: config.get_float("intercom_cooldown", 120.),
            intercom_max_speech_time: config.get_float("intercom_max_speech_time", 20.),
            use_global_bans: config.get_bool("use_global_bans", true),
            gban_ban_ip: config.get_bool("gban_ban_ip", false),
            save_metrics: config.get_bool("save_metrics", true),
            player_info_range: config.get_float("player_info_range", 10.),
            nickname_filter: config.get_string("nickname_filter", ""),
            nickname_filter_replacement: config.get_string("nickname_filter_replacement", ""),
            ip_banning: config.get_bool("ip_banning", false),
            ban_nickname_maxlength: config.get_int("ban_nickname_maxlength", 30).max(0) as usize,
            ban_nickname_trimunicode: config.get_bool("ban_nickname_trimunicode", true),
            broadcast_kicks: config.get_bool("broadcast_kicks", false),
            broadcast_bans: config.get_bool("broadcast_bans", true),
            broadcast_kick_text: config.get_string("broadcast_kick_text", "%nick% has been kicked from this server."),
            broadcast_ban_text: config.get_string("broadcast_ban_text", "%nick% has been banned from this server."),
            broadcast_kick_duration: config.get_ushort("broadcast_kick_duration", 5),
            broadcast_ban_duration: config.get_ushort("broadcast_ban_duration", 5),
            max_players,
            reserved_slots,
            disconnect_drop: config.get_bool("disconnect_drop", true),
            players_limit,
            max_connections: capacity.wrapping_mul(2).wrapping_add(50),
            delay_volume_threshold: (max_players.clamp(5, 125) * 2) as u8,
            server_name: config.get_string("server_name", "My Server Name"),
            player_list_title: config.get_string("player_list_title", ""),
            player_list_title_rate: config.get_float("player_list_title_rate", 5.),
            server_ip,
            ipv4_bind_ip: bind("ipv4_bind_ip", "0.0.0.0"),
            ipv6_bind_ip: bind("ipv6_bind_ip", "::"),
            forward_ports: config.get_bool("forward_ports", true),
            use_native_sockets: config.get_bool("use_native_sockets", true),
            disable_global_badges: config.get_bool("disable_global_badges", false),
            hide_staff_badges_by_default: config.get_bool("hide_staff_badges_by_default", false),
            hide_management_badges_by_default: config.get_bool("hide_management_badges_by_default", false),
            hide_patreon_badges_by_default: config.get_bool("hide_patreon_badges_by_default", false),
            hide_global_badges: config.get_bool("hide_global_badges", false),
            disable_ban_bypass: config.get_bool("disable_ban_bypass", false),
            contact_email: config.get_string("contact_email", ""),
            serverinfo_pastebin_id: config.get_string("serverinfo_pastebin_id", "7wV681fT"),
            enable_query: config.get_bool("enable_query", false),
            query_port_shift: config.get_int("query_port_shift", 0),
            query_bind_ip1: config.get_string("query_bind_ip1", "0.0.0.0"),
            query_bind_ip2: config.get_string("query_bind_ip2", "::"),
            query_administrator_password: config.get_string("query_administrator_password", ""),
            query_socket_ip1_dualmode: config.get_bool("query_socket_ip1_dualmode", false),
            query_socket_ip1_linger: config.get_bool("query_socket_ip1_linger", false),
            query_socket_ip2_dualmode: config.get_bool("query_socket_ip2_dualmode", false),
            query_socket_ip2_linger: config.get_bool("query_socket_ip2_linger", false),
            query_clients_limit: config.get_int("query_clients_limit", 10).max(1),
            query_rx_buffer_size: config.get_ushort("query_rx_buffer_size", 4096),
            query_maximum_time_difference: config
                .get_int("query_maximum_time_difference", 120)
                .max(0),
            query_kick_power: config.get_byte("query_kick_power", u8::MAX),
            query_permissions: config.get_ulong("query_permissions", u64::MAX),
            query_timeout_time: config.get_ushort("query_timeout_time", 10000).max(500),
            ratelimit_player_interact_threshold: config
                .get_uint("ratelimit_playerInteract_threshold", 60),
            ratelimit_player_interact_window: config.get_uint("ratelimit_playerInteract_window", 5),
            ratelimit_commands_threshold: config.get_uint("ratelimit_commands_threshold", 150),
            ratelimit_commands_window: config.get_uint("ratelimit_commands_window", 3),
        }
    }
}
