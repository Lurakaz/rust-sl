use super::*;
use crate::{
    damage::Footprint,
    roles::{PlayerRoleManager, SpawnPoint},
    Game,
};
use sl_config::GameConfig;
use sl_core::EntityStore;
use sl_mirror::{
    messages::{NotReadyMessage, RpcMessage},
    message_id,
};
use sl_netlib::{NetConfig, NetHandle, NetManager};

#[test]
fn rpc_hashes_match_weaver() {
    for (name, hash) in [
        (SHOW_SUMMARY_RPC, -173396156i32),
        (HIDE_SUMMARY_RPC, 593541252),
        (DIM_SCREEN_RPC, -1745793588),
        (UNDIM_SCREEN_RPC, 44991443),
        (ROUND_STARTED_RPC, -2093950497),
    ] {
        assert_eq!(function_hash(name), hash as u16, "{name}");
    }
}

#[test]
fn show_round_summary_payload() {
    let start = SumInfo {
        class_ds: 3,
        scientists: 2,
        mtf_and_guards: 1,
        scps_except_zombies: 2,
        ..Default::default()
    };
    let finish = SumInfo {
        class_ds: 1,
        zombies: 1,
        warhead_kills: -1,
        flamingos: 258,
        ..Default::default()
    };
    let w = summary_payload(&start, &finish, LeadingTeam::Anomalies, 1, 2, 3, 10, 300);
    let mut expected = Vec::new();
    for v in [3, 2, 0, 1, 2, 0, 0, 0, 1, 0, 0, 0, 0, 1, -1, 258] {
        expected.extend(i32::to_le_bytes(v));
    }
    expected.push(2);
    for v in [1, 2, 3, 10, 300] {
        expected.extend(i32::to_le_bytes(v));
    }
    assert_eq!(w.as_slice(), expected);
    assert_eq!(w.as_slice().len(), 85);
}

#[test]
fn round_restart_message_encoding() {
    let id = message_id("RoundRestarting.RoundRestartMessage").to_le_bytes();
    let cases = [
        (RoundRestartMessage::regular(), vec![0]),
        (RoundRestartMessage::reboot(24.2), vec![1, 25]),
        (RoundRestartMessage::reboot(300.), vec![1, 255]),
        (RoundRestartMessage::reboot(-4.), vec![1, 0]),
        (RoundRestartMessage::redirect(7778, 3.), vec![2, 0x62, 0x1e, 3]),
    ];
    for (msg, body) in cases {
        let mut w = NetworkWriter::new();
        msg.pack(&mut w).unwrap();
        assert_eq!(&w.as_slice()[..2], id);
        assert_eq!(&w.as_slice()[2..], body);
        let mut r = NetworkReader::new(w.as_slice());
        let read = RoundRestartMessage::unpack(&mut r).unwrap();
        assert_eq!(read.kind, msg.kind);
        assert_eq!(read.new_port, msg.new_port);
        assert_eq!(read.reconnect_delay, f32::from(body.last().copied().unwrap()));
    }
}

#[test]
fn end_conditions() {
    let list = |f: fn(&mut SumInfo)| {
        let mut l = SumInfo::default();
        f(&mut l);
        l
    };
    use LeadingTeam::*;
    let cases: [(SumInfo, i32, Option<LeadingTeam>); 12] = [
        (list(|_| {}), 0, Some(Draw)),
        (list(|l| l.scientists = 1), 0, Some(FacilityForces)),
        (list(|l| l.mtf_and_guards = 2), 0, Some(FacilityForces)),
        (list(|l| l.class_ds = 2), 0, Some(ChaosInsurgency)),
        (list(|l| l.chaos_insurgents = 1), 0, Some(ChaosInsurgency)),
        (list(|l| l.zombies = 3), 0, Some(Anomalies)),
        (list(|l| l.flamingos = 1), 0, Some(Flamingos)),
        (list(|_| {}), 1, Some(Draw)),
        (list(|l| l.scps_except_zombies = 1), 1, None),
        (list(|l| { l.scientists = 1; l.class_ds = 1 }), 0, None),
        (list(|l| { l.zombies = 1; l.flamingos = 1 }), 0, None),
        // Warhead kills never count as a side.
        (list(|l| { l.warhead_kills = 5; l.scps_except_zombies = 1 }), 0, Some(Anomalies)),
    ];
    for (l, extra, expected) in cases {
        let (sides, leading) = sides(&l, extra);
        assert_eq!((sides <= 1).then_some(leading), expected, "{l:?} {extra}");
    }
}

#[test]
fn census_splits_zombies_and_flamingos() {
    let mut l = SumInfo::default();
    for role in [
        Role::Scp0492,
        Role::Scp173,
        Role::ZombieFlamingo,
        Role::Flamingo,
        Role::AlphaFlamingo,
        Role::NtfFlamingo,
        Role::ChaosFlamingo,
        Role::Tutorial,
        Role::Spectator,
        Role::FacilityGuard,
    ] {
        l.count(role);
    }
    assert_eq!(
        l,
        SumInfo {
            zombies: 1,
            scps_except_zombies: 2,
            flamingos: 2,
            mtf_and_guards: 2,
            chaos_insurgents: 1,
            ..Default::default()
        }
    );
}

#[test]
fn command_modes() {
    for (arg, mode) in [
        ("1", Some(true)),
        ("ENABLE", Some(true)),
        ("On", Some(true)),
        ("false", Some(false)),
        ("off", Some(false)),
        ("toggle", None),
    ] {
        assert_eq!(command_mode(arg), mode);
    }
}

struct Facility {
    net: NetHandle,
    srv: Server,
    world: World,
    host: u32,
    players: Vec<u32>,
}
impl Drop for Facility {
    fn drop(&mut self) {
        self.net.stop();
    }
}
impl Facility {
    async fn new(count: i32, config: GameConfig) -> Self {
        let (net, _events) = NetManager::start(NetConfig {
            port: 0,
            bind_v4: std::net::Ipv4Addr::LOCALHOST,
            bind_v6: None,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut srv = Server::new(net.clone(), Default::default());
        let mut world = World::new(
            GameConfig {
                online_mode: false,
                map_seed: 1,
                ..config
            },
            Default::default(),
            Default::default(),
        );
        let host = world.spawn_host(&mut srv);
        let mut players = Vec::new();
        for peer in 0..count {
            srv.on_transport_connected(peer, "127.0.0.1:5555".parse().unwrap(), &mut world);
            world.on_add_player(&mut srv, peer + 1);
            players.push(srv.connection(peer + 1).unwrap().identity.unwrap());
        }
        Self {
            net,
            srv,
            world,
            host,
            players,
        }
    }
    fn update(&mut self, dt: f32) {
        self.world.update(&mut self.srv, dt);
    }
    fn set_role(&mut self, id: u32, role: Role, reason: RoleChangeReason) {
        self.world.server_set_role(
            &mut self.srv,
            id,
            PlayerRoleManager {
                role,
                reason,
                point: SpawnPoint {
                    waypoint: 32,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
    }
    /// Every message queued for a connection on one channel.
    fn messages(&mut self, conn: ConnId, channel: u8) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        while let Some(batch) = self.srv.pop_outgoing(conn, channel) {
            let mut reader = sl_mirror::Unbatcher::new();
            reader.add_batch(&batch).unwrap();
            while let Some((bytes, _)) = reader.get_next_message().unwrap() {
                out.push(bytes.to_vec());
            }
        }
        out
    }
    /// RPC payloads of one function queued for a connection.
    fn rpcs(&mut self, conn: ConnId, function: &str) -> Vec<Vec<u8>> {
        self.messages(conn, RELIABLE)
            .into_iter()
            .filter_map(|m| {
                let mut r = NetworkReader::new(&m);
                let rpc = RpcMessage::unpack(&mut r).ok()?;
                (rpc.function_hash == function_hash(function))
                    .then(|| rpc.payload.unwrap_or_default().to_vec())
            })
            .collect()
    }
    fn summary(&self) -> &RoundSummary {
        self.world.round.summary.as_ref().unwrap()
    }
}

fn round_config() -> GameConfig {
    GameConfig {
        lobby_waiting_time: 2,
        max_players: 5,
        ..Default::default()
    }
}

#[tokio::test]
async fn lobby_lock_holds_the_countdown_and_forcestart_overrides_it() {
    let mut f = Facility::new(2, round_config()).await;
    assert_eq!(
        f.world.console_command(&mut f.srv, "/lobbylock"),
        Some("LOBBYLOCK#Lobby lock enabled!".into())
    );
    for _ in 0..5 {
        f.update(1.);
    }
    assert_eq!(f.world.round_start_timer(), Some(-2));
    assert!(!f.world.round_in_progress());
    // GameConsoleCommandHandler has no lobbylock.
    assert_eq!(
        f.world.console_command(&mut f.srv, "ll"),
        Some("Command ll does not exist!".into())
    );
    assert_eq!(
        f.world.console_command(&mut f.srv, "fs"),
        Some("Done! Forced round start.".into())
    );
    assert_eq!(f.world.round_start_timer(), Some(-1));
    f.update(1.);
    assert!(f.world.round_in_progress());
    assert_eq!(
        f.world.console_command(&mut f.srv, "/forcestart"),
        Some("FORCESTART#This command can only be ran while in the lobby.".into())
    );
    assert_eq!(
        f.world.console_command(&mut f.srv, "/ll"),
        Some("LL#This command can only be ran while in the lobby.".into())
    );
    assert_eq!(
        f.world.console_command(&mut f.srv, "/server_event nope"),
        Some("SERVER_EVENT#Invalid subcommand!".into())
    );
    assert_eq!(
        f.world.console_command(&mut f.srv, "/unknowncmd"),
        Some("SYSTEM#Unknown command!".into())
    );
    // The start census follows RoundStart assignments.
    let start = f.summary().class_list_start;
    assert_eq!(start.class_ds + start.scps_except_zombies + start.scientists, 2);
}

#[tokio::test]
async fn players_need_round_events_permission() {
    let mut f = Facility::new(1, round_config()).await;
    let n = f.players[0];
    let sender = CommandSender::Player(n);
    assert_eq!(
        f.world.round_command(&mut f.srv, sender, "RL", &[], true),
        Some((false, NO_PERMISSION.into()))
    );
    assert!(!f.world.round.round_lock);
    f.world.sessions.get_mut(&n).unwrap().permissions = ROUND_EVENTS;
    assert_eq!(
        f.world.round_command(&mut f.srv, sender, "rlock", &["on"], true),
        Some((true, "Round lock enabled!".into()))
    );
    assert_eq!(
        f.world.round_command(&mut f.srv, sender, "rl", &["enable"], true),
        Some((true, "Round lock enabled!".into()))
    );
    assert_eq!(
        f.world.round_command(&mut f.srv, sender, "rl", &["what"], true),
        Some((true, "Round lock disabled!".into()))
    );
    // RemoteAdmin only.
    assert_eq!(f.world.round_command(&mut f.srv, sender, "rl", &[], false), None);
    assert_eq!(f.world.round_command(&mut f.srv, sender, "noclip", &[], true), None);
}

#[tokio::test]
async fn kills_escapes_and_revives_feed_the_counters() {
    let mut f = Facility::new(3, round_config()).await;
    let [a, b, c] = [f.players[0], f.players[1], f.players[2]];
    f.set_role(a, Role::ClassD, RoleChangeReason::RoundStart);
    f.set_role(b, Role::Scientist, RoleChangeReason::LateJoin);
    f.set_role(c, Role::Scp049, RoleChangeReason::RoundStart);
    // Re-rolling a RoundStart role moves the count.
    f.set_role(a, Role::FacilityGuard, RoleChangeReason::RoundStart);
    let start = f.summary().class_list_start;
    assert_eq!(
        (start.class_ds, start.scientists, start.mtf_and_guards, start.scps_except_zombies),
        (0, 1, 1, 1)
    );
    let (net_id, component) = (f.summary().net_id, f.summary().component);
    let summary_bytes = |w: &mut World| {
        let mut buf = NetworkWriter::new();
        w.serialize(net_id, component, &mut buf, true).unwrap();
        buf.as_slice().to_vec()
    };
    // Target count lags one role change (the hook runs before the role is applied).
    let mut buf = summary_bytes(&mut f.world);
    assert_eq!(buf[4..8], 2i32.to_le_bytes());
    assert!(f.world.has_changes(net_id, component));
    f.world.update_target_count();
    buf = summary_bytes(&mut f.world);
    assert_eq!(buf[4..8], 2i32.to_le_bytes());

    f.set_role(b, Role::NtfSpecialist, RoleChangeReason::Escaped);
    f.set_role(a, Role::ChaosConscript, RoleChangeReason::Escaped);
    f.set_role(a, Role::Scp0492, RoleChangeReason::Revived);
    f.set_role(b, Role::Flamingo, RoleChangeReason::Revived);
    let attacker = Footprint {
        is_set: true,
        role: Role::Scp049,
        ..Default::default()
    };
    let human = Footprint {
        is_set: true,
        role: Role::ClassD,
        ..Default::default()
    };
    f.world.kill_player(
        &mut f.srv,
        b,
        DamageHandler::scp(attacker.clone(), -1., translations::ZOMBIE),
    );
    f.world.round_on_died(&DamageHandler::universal(-1., translations::POCKET_DECAY));
    f.world.round_on_died(&DamageHandler::universal(-1., translations::FALLDOWN));
    f.world.round_on_died(&DamageHandler::new(Kind::Scp1507, -1., human));
    f.world.round_on_died(&DamageHandler::new(Kind::Warhead, -1., attacker));
    let s = f.summary();
    assert_eq!(s.kills, 5);
    assert_eq!(s.killed_by_scps, 2);
    assert_eq!(s.escaped_scientists, 1);
    assert_eq!(s.escaped_class_d, 1);
    assert_eq!(s.changed_into_zombies, 1);
    assert_eq!(s.class_list_start.zombies, 1);
}

#[tokio::test]
async fn full_round_ends_shows_summary_and_fast_restarts() {
    let mut f = Facility::new(2, round_config()).await;
    let old_host = f.host;
    let conns: Vec<ConnId> = f.players.iter().map(|p| f.world.sessions[p].conn).collect();
    let users: Vec<String> = f
        .players
        .iter()
        .map(|p| f.world.sessions[p].user.clone().unwrap())
        .collect();
    for _ in 0..4 {
        f.update(1.);
    }
    assert!(f.world.round_in_progress());
    let start = f.summary().class_list_start;
    for &p in &f.players.clone() {
        f.set_role(p, Role::ClassD, RoleChangeReason::RemoteAdmin);
    }
    // Round lock keeps the round going; RoundSummary's first 15 s also do.
    assert_eq!(
        f.world.console_command(&mut f.srv, "/roundlock"),
        Some("ROUNDLOCK#Round lock enabled!".into())
    );
    for _ in 0..10 {
        f.update(2.5);
    }
    assert!(!f.summary().is_round_ended);
    f.world.console_command(&mut f.srv, "/rl 0");
    f.messages(conns[0], RELIABLE);
    f.update(2.5);
    assert!(f.summary().is_round_ended);
    assert!(matches!(
        f.summary().phase,
        Phase::Ending {
            leading: LeadingTeam::ChaosInsurgency,
            ..
        }
    ));
    f.update(1.5);
    let shown = f.rpcs(conns[0], SHOW_SUMMARY_RPC);
    assert_eq!(shown.len(), 1);
    let finish = SumInfo {
        class_ds: 2,
        warhead_kills: -1,
        ..Default::default()
    };
    let expected = summary_payload(&start, &finish, LeadingTeam::ChaosInsurgency, 0, 0, 0, 10, 0);
    assert_eq!(shown[0][..77], expected.as_slice()[..77]);
    // restart_cd - 1 seconds, then the screen dims.
    f.update(8.9);
    assert!(f.rpcs(conns[0], DIM_SCREEN_RPC).is_empty());
    f.update(0.2);
    assert_eq!(f.rpcs(conns[0], DIM_SCREEN_RPC).len(), 1);
    f.update(1.);
    assert_eq!(f.world.take_round_events(), [RoundEvent::RestartTriggered, RoundEvent::Restarted]);
    // Ready clients stay connected, are marked for fast reload and reload the facility.
    let restart = f.messages(conns[0], 4);
    assert_eq!(restart.len(), 1);
    let mut regular = NetworkWriter::new();
    RoundRestartMessage::regular().pack(&mut regular).unwrap();
    assert_eq!(restart[0], regular.as_slice());
    // The seed and the rest of the next round wait until the client has loaded the scene. It would
    // forget them otherwise, because RoundRestartMessage comes on another channel.
    let sent = f.messages(conns[0], RELIABLE);
    assert_eq!(sent.last().unwrap().as_slice(), NotReadyMessage::id().to_le_bytes());
    let seed = crate::facility::seed_message(f.world.seed.unwrap());
    assert!(sent.iter().all(|m| m[..2] != seed.as_slice()[..2]));
    for (&conn, user) in conns.iter().zip(&users) {
        let c = f.srv.connection(conn).unwrap();
        assert!(!c.is_ready && c.identity.is_none());
        assert!(f.world.auth.preauth.user_id_fast_reload.contains_key(user));
    }
    assert_eq!(f.world.round.uptime_rounds, 1);
    assert!(f.world.sessions.is_empty());
    let host = f.world.host.unwrap();
    assert!(host > old_host);
    assert!(f.srv.identity(old_host).is_none());
    assert_eq!(f.world.round_start_timer(), Some(-2));
    assert!(!f.world.round_in_progress());
    assert_eq!(f.summary().class_list_start, SumInfo::default());
    // The reloaded client asks for its player again and the lobby counts it.
    for &conn in &conns {
        f.srv.set_client_ready(conn, &mut f.world);
        assert_eq!(f.messages(conn, RELIABLE)[0], seed.as_slice());
        f.world.on_add_player(&mut f.srv, conn);
        assert!(!f.messages(conn, RELIABLE).is_empty());
    }
    assert_eq!(f.world.sessions.len(), 2);
    f.update(1.);
    assert_eq!(f.world.round_start_timer(), Some(1));
}

#[tokio::test]
async fn round_lock_cancels_a_pending_restart() {
    let mut f = Facility::new(2, round_config()).await;
    let conn = f.world.sessions[&f.players[0]].conn;
    for _ in 0..4 {
        f.update(1.);
    }
    for &p in &f.players.clone() {
        f.set_role(p, Role::Scientist, RoleChangeReason::RemoteAdmin);
    }
    for _ in 0..7 {
        f.update(2.5);
    }
    assert!(f.summary().is_round_ended);
    f.update(1.5);
    assert!(matches!(f.summary().phase, Phase::Restarting { dimmed: false, .. }));
    f.messages(conn, RELIABLE);
    assert_eq!(
        f.world.console_command(&mut f.srv, "/rl"),
        Some("RL#Round lock enabled!".into())
    );
    assert!(!f.summary().is_round_ended);
    assert_eq!(f.summary().phase, Phase::Waiting(CHECK_INTERVAL));
    let hashes: Vec<u16> = f
        .messages(conn, RELIABLE)
        .into_iter()
        .filter_map(|m| {
            RpcMessage::unpack(&mut NetworkReader::new(&m))
                .ok()
                .map(|r| r.function_hash)
        })
        .collect();
    assert_eq!(
        hashes,
        [function_hash(HIDE_SUMMARY_RPC), function_hash(UNDIM_SCREEN_RPC)]
    );
    // Locked: no restart however long the round runs.
    for _ in 0..8 {
        f.update(2.5);
    }
    assert_eq!(f.world.round.uptime_rounds, 0);
    assert!(!f.summary().is_round_ended);
}

#[tokio::test]
async fn rounds_limit_reboots_the_process() {
    let mut f = Facility::new(1, GameConfig {
        restart_after_rounds: 1,
        ..round_config()
    })
    .await;
    let conn = f.world.sessions[&f.players[0]].conn;
    f.world.round.bootup_time = Some(12.3);
    f.world.console_command(&mut f.srv, "rr");
    f.update(0.1);
    assert_eq!(f.world.round.uptime_rounds, 1);
    f.world.take_round_events();
    f.messages(conn, 4);
    f.world.console_command(&mut f.srv, "/server_event restart");
    f.update(0.1);
    assert_eq!(
        f.world.take_round_events(),
        [RoundEvent::RestartTriggered, RoundEvent::Output(22), RoundEvent::Quit { restart: true }]
    );
    let restart = f.messages(conn, 4);
    assert_eq!(&restart[0][2..], [1, 13]);
}
