use super::*;
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "sl-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn scalar_prefix_default_and_case() {
    let c = YamlConfig::from_text(
        "name:no space\r\nname: DEFAULT\r\nname: last\nkey: default\nempty: \nother:  x  ",
    );
    assert_eq!(c.try_get_string("missing"), None);
    assert_eq!(c.get_raw_string("missing"), "default");
    assert_eq!(c.get_string("name", "fallback"), "DEFAULT");
    assert_eq!(c.get_string("key", "fallback"), "fallback");
    assert_eq!(c.get_string("empty", "fallback"), "");
    assert_eq!(c.get_string("other", ""), " x  ");
    assert_eq!(c.get_int("name", 7), 7);
    assert_eq!(
        c.get_keys().collect::<Vec<_>>(),
        ["name", "name", "name", "key", "empty", "other"]
    );
}

#[test]
fn signed_numbers_comma_decimals_and_strict_booleans() {
    let c = YamlConfig::from_text(
        "a:  TrUE \nb: faLse\nc: 1\nd: yes\ne:  +12 \nf: -1,5\ng: 2,5e2\nh: 256\ni: -9",
    );
    assert!(c.get_bool("a", false));
    for key in ["b", "c", "d"] {
        assert!(!c.get_bool(key, false));
    }
    assert!(!c.get_bool("b", true));
    assert!(c.get_bool("c", true));
    assert_eq!(c.get_short("e", 0), 12);
    assert_eq!(c.get_float("f", 0.), -1.5);
    assert_eq!(c.get_double("g", 0.), 250.);
    assert_eq!(c.get_byte("h", 1), 1);
    assert_eq!(c.get_long("i", 0), -9);
    assert_eq!(c.get_ulong("i", 9), 9);
}

#[test]
fn block_inline_and_empty_lists() {
    let c = YamlConfig::from_text("a:\n# comment\n - one  \n -  two\nb: [a, b,  c]\nc: []  \n - ignored\nd_long: []\nd:\n - unreachable");
    let mut list = vec!["old".into()];
    c.get_string_collection("a", &mut list);
    assert_eq!(list, ["one", " two"]);
    assert!(c.is_list("a"));
    assert!(!c.is_list("b"));
    assert_eq!(c.get_string_list("b"), ["a", "b", " c"]);
    assert!(c.get_string_list("c").is_empty());
    assert!(c.get_string_list("d").is_empty());
    assert!(c.get_string_list("missing").is_empty());
}

#[test]
fn typed_lists_and_dictionaries() -> io::Result<()> {
    let c = YamlConfig::from_text("map:\n - key: first: suffix\n - invalid\n - key: last\n - x: 2\nnums: [1, -2]\nflags: [True,false]\nbad: [1,y]");
    let map = c.get_string_dictionary("map");
    assert_eq!(map.len(), 2);
    assert_eq!(map["key"], "first: suffix");
    assert_eq!(map["x"], "2");
    assert_eq!(c.get_int_list("nums")?, [1, -2]);
    assert!(c.get_uint_list("nums").is_err());
    assert_eq!(c.get_bool_list("flags")?, [true, false]);
    assert!(c.get_int_list("bad").is_err());
    Ok(())
}

#[test]
fn file_edits_and_virtual_merge() -> io::Result<()> {
    let dir = TempDir::new()?;
    let path = dir.0.join("test.txt");
    fs::write(
        &path,
        "\u{feff}x: first\r\n# keep\nbad line\nlist:\n - a\n# keep\n - b\nend: x\n",
    )?;
    let mut c = YamlConfig::load(&path, true)?;
    assert_eq!(
        c.raw_data(),
        ["x: first", "list:", " - a", " - b", "end: x"]
    );
    c.set_string("x", Some("second"))?;
    c.set_string("new", Some("added"))?;
    c.set_string_list_item("list", Some("a"), Some("c"))?;
    c.set_string_list_item("list", Some("b"), None)?;
    c.set_string_list_item("list", Some("missing"), Some("d"))?;
    c.set_string("end", None)?;
    assert_eq!(c.get_string_list("list"), ["c", "d"]);
    assert_eq!(c.try_get_string("new"), Some("added"));
    assert_eq!(c.try_get_string("end"), None);
    let saved = fs::read_to_string(&path)?;
    assert!(saved.contains("# keep") && saved.contains("bad line"));
    c.merge(&YamlConfig::from_text(
        "x: ignored\ny: ignored\nz:\n - discarded",
    ))?;
    assert!(c.is_virtual());
    assert_eq!(c.try_get_string("x"), Some("second"));
    assert_eq!(c.try_get_string("y"), None);
    assert!(!c.is_list("z"));
    c.set_string("x", Some("memory"))?;
    assert_eq!(c.try_get_string("x"), Some("memory"));
    assert!(!c.reload()?);
    assert_eq!(fs::read_to_string(&path)?, saved);
    Ok(())
}

#[test]
fn validation_and_template_writeback() -> io::Result<()> {
    let dir = TempDir::new()?;
    let template = dir.0.join("config_gameplay.template.txt");
    let path = dir.0.join("config_gameplay.txt");
    fs::write(
        &template,
        "# top\nbad: true\nmissing: 123\nroles:\n - one\n# note\n - two\nempty: []",
    )?;
    let original = "broken\nbad: yes\r\nbad: true\n";
    fs::write(&path, original)?;
    let disabled = YamlConfig::load_with_templates(&path, true, &dir.0)?;
    assert!(!disabled.get_bool("bad", false));
    assert_eq!(fs::read_to_string(&path)?, original);
    let mut c = YamlConfig::load_with_templates(&path, false, &dir.0)?;
    assert_eq!(c.try_get_string("missing"), Some("default"));
    assert_eq!(c.get_string_list("roles"), ["one", "two"]);
    assert_eq!(c.try_get_string("empty"), Some("[]"));
    assert!(!c.get_bool("bad", false));
    let saved = fs::read_to_string(&path)?;
    assert!(saved.contains("#INVALID - broken"));
    assert_eq!(saved.matches("#INVALID BOOL - bad: ").count(), 2);
    assert!(saved.contains("#ADDED BY CONFIG VALIDATOR"));
    assert!(saved.contains("#LIST - [] equals to empty"));
    assert_eq!(c.try_get_string("bad"), Some("yes"));
    assert!(c.reload()?);
    assert_eq!(c.try_get_string("bad"), None);
    assert_eq!(fs::read_to_string(&path)?, saved);
    Ok(())
}

#[test]
fn folder_overrides_template_copy_and_shared_reservations() -> io::Result<()> {
    let dir = TempDir::new()?;
    let mut paths = ConfigPaths::new(7777);
    paths.refresh_app_folder(&YamlConfig::from_text("gamedir_for_configs: true"));
    assert_eq!(
        paths.get_app_folder(false, true, ""),
        PathBuf::from("AppData/config/7777")
    );
    paths.set_app_folder(&format!(" \"{}\\/\" ", dir.0.display()));
    paths.templates = dir.0.clone();
    fs::write(
        dir.0.join("config_gameplay.template.txt"),
        "max_players: 12\n",
    )?;
    fs::write(
        dir.0.join("config_sharing.template.txt"),
        "reserved_slots: shared",
    )?;
    let local = paths.get_config_path("config_gameplay")?;
    assert_eq!(local, dir.0.join("config/7777/config_gameplay.txt"));
    fs::write(&local, "max_players: 17\n")?;
    let shared = dir.0.join("config/shared");
    fs::create_dir_all(&shared)?;
    fs::write(
        shared.join("UserIDReservedSlots.txt"),
        "  # x@a\na@b\n a@b\nc@d\nbad",
    )?;
    let game = GameConfig::load(&paths, &YamlConfig::default(), false)?;
    assert_eq!(
        (game.max_players, game.reserved_slots, game.max_connections),
        (17, 2, 88)
    );
    paths.set_config_folder(dir.0.to_str().unwrap());
    assert_eq!(paths.get_app_folder(false, true, ""), dir.0);
    assert_eq!(paths.get_app_folder(false, true, "shared"), shared);
    Ok(())
}

#[test]
fn relative_time_units_and_failures() {
    for (time, expected) in [
        (" 2 ", 14),
        ("-2s", -2),
        ("3S", 3),
        ("+4m", 240),
        ("2H", 7200),
        ("1h", 3600),
        ("1d", 86400),
        ("1D", 86400),
        ("1M", 2592000),
        ("1Y", 31536000),
        ("2y", 63072000),
        ("1 m", 60),
    ] {
        assert_eq!(relative_time_to_seconds(time, 7), Some(expected), "{time}");
    }
    for time in [
        "",
        "s",
        "2w",
        "1h30m",
        "1.5h",
        "10s ",
        "9223372036854775808",
        "💥",
    ] {
        assert_eq!(relative_time_to_seconds(time, 1), None, "{time}");
    }
}

#[test]
fn startup_defaults_and_limits() {
    let game = GameConfig::default();
    assert_eq!(game.server_tickrate, 60);
    assert_eq!(game.server_name, "My Server Name");
    assert_eq!(
        (game.max_players, game.max_connections, game.players_limit),
        (20, 90, -1)
    );
    assert!(
        game.preauth_challenge
            && game.use_global_bans
            && game.forward_ports
            && game.use_native_sockets
    );
    assert_eq!(game.preauth_challenge_mode, "reply");
    assert_eq!(game.preauth_challenge_secret_length, 5);
    assert_eq!(game.challenge_secret_len(), 0);
    assert_eq!(game.query_permissions, u64::MAX);
    let cfg = YamlConfig::from_text("max_players: 200\nreserved_slots: -2\nserver_tickrate: -2\nidle_mode_tickrate: -1\npreauth_challenge_mode: SHA1\nquery_timeout_time: 1\nratelimit_playerInteract_window: 33\ncustom_whitelist: true");
    let policy = YamlConfig::from_text("players_limit: 25\nipv4_bind_ip: 127.0.0.2");
    let game = GameConfig::from_yaml(&cfg, &policy, 10);
    assert_eq!(
        (game.max_players, game.reserved_slots, game.max_connections),
        (200, 0, 100)
    );
    assert_eq!(game.delay_volume_threshold, 250);
    assert_eq!(game.ipv4_bind_ip, "127.0.0.2");
    assert_eq!(game.query_timeout_time, 500);
    assert_eq!(game.ratelimit_player_interact_window, 33);
    assert_eq!(game.challenge_secret_len(), 5);
    assert!(game.whitelist_enabled);
    assert_eq!((game.server_tickrate, game.idle_mode_tickrate), (60, -1));
}

#[test]
fn proxy_geoblocking_and_webhook_gates() {
    let cfg = YamlConfig::from_text("geoblocking_mode: blacklist\ngeoblocking_blacklist: [de, DE, br]\nenable_proxy_ip_passthrough: true\ntrusted_proxies_ip_addresses: [::1, invalid]\nreport_send_using_discord_webhook: true\nreport_discord_webhook_url: example");
    let game = GameConfig::from_yaml(&cfg, &YamlConfig::default(), 0);
    assert_eq!(game.geoblocking_mode, GeoblockingMode::Blacklist);
    assert_eq!(game.geoblocking_list.len(), 2);
    assert!(game.geoblocking_list.contains("BR"));
    assert!(game.enable_proxy_ip_passthrough);
    assert_eq!(game.trusted_proxies_ip_addresses.len(), 1);
    assert!(game.report_send_using_discord_webhook);
    assert_eq!(game.ff_detector_webhook_url, "example");
    let cfg = YamlConfig::from_text("online_mode: false\nenable_proxy_ip_passthrough: true\ntrusted_proxies_ip_addresses: [::1]\nreport_send_using_discord_webhook: true");
    let game = GameConfig::from_yaml(&cfg, &YamlConfig::default(), 0);
    assert!(!game.enable_proxy_ip_passthrough);
    assert!(!game.report_send_using_discord_webhook);
    assert_eq!(game.server_ip, "127.0.0.1");
}

#[test]
fn detector_options_and_all_or_nothing_ban_times() {
    let cfg = YamlConfig::from_text("ff_detector_explosion_after_disconnecting_action: Kick\nff_detector_round_action: KiLL\nff_detector_round_ban_time: 2m\nff_detector_life_adminchat_enable: true\nff_detector_spawn_broadcast_enable: true\nff_detector_spawn_broadcast_message: custom");
    let game = GameConfig::from_yaml(&cfg, &YamlConfig::default(), 0);
    assert_eq!(game.ff_detector_round.action, FriendlyFireAction::Kill);
    assert_eq!(game.ff_detector_round.ban_time, 120);
    assert_eq!(
        game.ff_detector_explosion_after_disconnecting.action,
        FriendlyFireAction::Noop
    );
    assert_eq!(
        game.ff_detector_spawn.broadcast_message.as_deref(),
        Some("custom")
    );
    assert_eq!(
        game.ff_detector_life.adminchat_message.as_deref(),
        Some("%nick has been banned for teamkilling (life detector).")
    );
    let cfg =
        YamlConfig::from_text("ff_detector_round_ban_time: 20m\nff_detector_window_ban_time: x");
    let game = GameConfig::from_yaml(&cfg, &YamlConfig::default(), 0);
    assert_eq!(
        [
            game.ff_detector_round.ban_time,
            game.ff_detector_life.ban_time,
            game.ff_detector_window.ban_time,
            game.ff_detector_spawn.ban_time,
            game.ff_detector_explosion_after_disconnecting.ban_time
        ],
        [86400, 86400, 57600, 172800, 172800]
    );
}
