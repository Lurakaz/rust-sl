use super::*;
use crate::{
    roles::RoleTypeId as Role,
    round::CommandSender,
    state::{Decontamination, Inventory, Item, RoundStart},
    test_support::Lobby,
    world::Behaviour,
};
use sl_mirror::{NetworkWriter, WireWrite};

async fn facility(count: usize, cfg: GameConfig) -> Lobby {
    let mut l = Lobby::new(count, GameConfig { map_seed: 1, ..cfg }).await;
    l.world.spawn_host(&mut l.server);
    l.server.begin_frame();
    l.drain();
    l
}

fn advance_to(l: &mut Lobby, remaining: f32) {
    let mut info = l.world.warhead_state().unwrap().info;
    info.start = l.server.local_time() - f64::from(info.duration()) + f64::from(remaining);
    l.world.sync_warhead(info, 0.);
    l.world.update_warhead(&mut l.server);
}

#[test]
fn scenario_tables_and_resume_rounding() {
    for (cfg, id) in [
        (121, 0),
        (-116, 1),
        (100, 2),
        (90, 3),
        (81, 4),
        (70, 5),
        (69, 0),
        (i32::MIN, 0),
    ] {
        assert_eq!(WarheadInfo::initial(cfg).scenario, id);
    }
    let info = WarheadInfo {
        start: 7.,
        ..WarheadInfo::initial(90)
    };
    let end = 7. + f64::from(info.duration());
    assert_eq!(info.duration(), 101.6);
    for (remaining, expected) in [(101., 1), (71., 2), (70.99, 3), (30., 7), (11., 7)] {
        let resume = info.cancelled(end - remaining);
        assert_eq!(
            (resume.start, resume.kind, resume.scenario),
            (0., Scenario::Resume, expected)
        );
        assert_eq!(
            resume.duration(),
            f32::from(RESUME[expected as usize]) + 7.2
        );
    }
    let long = WarheadInfo {
        start: 10.,
        ..WarheadInfo::initial(110)
    };
    assert_eq!(long.cancelled(11.).scenario, 1);
}

#[test]
fn mirror_sync_info_is_conditional_and_subtitles_are_counted() {
    let mut state = Warhead {
        info: WarheadInfo::initial(90),
        cooldown: 0.,
    };
    let mut w = NetworkWriter::new();
    state.serialize(&mut w, true, 0).unwrap();
    assert_eq!(w.as_slice(), &[0; 16]);
    state.info.start = 42.5;
    let mut w = NetworkWriter::new();
    state.serialize(&mut w, false, 1).unwrap();
    assert_eq!(&w.as_slice()[..8], &1u64.to_le_bytes());
    assert_eq!(&w.as_slice()[8..16], &42.5f64.to_le_bytes());
    assert_eq!(&w.as_slice()[16..], &[3, 0]);
    state.info.kind = Scenario::DeadmanSwitch;
    let mut w = NetworkWriter::new();
    state.info.write_to(&mut w).unwrap();
    assert_eq!(&w.as_slice()[8..], &[3, 2]);
    assert_eq!(
        &subtitle(24, Some("90")).as_slice()[2..],
        &[1, 1, 3, 0, b'9', b'0', 24]
    );
    assert_eq!(&subtitle(25, None).as_slice()[2..], &[1, 0, 25]);
    assert_eq!(function_hash(DETONATE), -34187085i32 as u16);
    assert_eq!(function_hash(GRANTED), 1769627351i32 as u16);
    assert_eq!(function_hash(DENIED), -1577515699i32 as u16);
}

#[tokio::test]
async fn start_cancel_cooldown_and_inevitable_boundary() {
    let mut l = facility(0, Default::default()).await;
    let now = l.server.local_time();
    l.world.start_warhead(&mut l.server, false, false, None);
    assert_eq!(l.world.warhead_state().unwrap().info.start, now);
    advance_to(&mut l, 90.);
    assert!(!l.world.warhead.doors_opened);
    advance_to(&mut l, 89.99);
    assert!(l.world.warhead.doors_opened);
    assert!(l.world.doors.list.iter().any(|d| d.vars.locks & 4 != 0));
    advance_to(&mut l, 10.01);
    l.world.cancel_warhead(&mut l.server, None);
    let state = l.world.warhead_state().unwrap();
    assert_eq!(state.cooldown, now + 40.);
    assert_eq!(state.info.scenario, 7);
    assert_eq!(state.info.kind, Scenario::Resume);
    assert!(!l.world.doors.list.iter().any(|d| d.vars.locks & 4 != 0));
    l.world.start_warhead(&mut l.server, false, false, None);
    assert_eq!(l.world.warhead_state().unwrap().info.start, 0.);
    l.world.warhead_command(&mut l.server, "DETONATION_START");
    assert_eq!(l.world.warhead_state().unwrap().info.duration(), 37.2);
    advance_to(&mut l, 10.);
    l.world.cancel_warhead(&mut l.server, None);
    assert_ne!(l.world.warhead_state().unwrap().info.start, 0.);
    advance_to(&mut l, 2.);
    assert!(!l.world.warhead.blast_shut);
    advance_to(&mut l, 1.999);
    assert!(l.world.warhead.blast_shut);
    for &(n, c, _) in &l.world.warhead.blast_doors {
        assert!(!l.world.get::<BlastDoor>(n, c).unwrap().open);
    }
}

#[tokio::test]
async fn panels_validate_collider_distance_lever_and_equipped_keycard() {
    let mut l = facility(1, Default::default()).await;
    let p = l.players[0];
    l.set_role(p, Role::Scientist);
    let w = &mut l.world;
    let srv = &mut l.server;
    let lever = w.warhead.lever.unwrap();
    let panel = w.warhead.surface.unwrap();
    w.uptime = 3.;
    srv.identity_mut(p).unwrap().position = lever.points[1].1;
    w.interact_warhead(srv, p, panel.net, 1);
    assert_eq!(w.warhead.last_denied, 0.);
    w.interact_warhead(srv, p, lever.net, 2);
    w.interact_warhead(srv, p, lever.net, 2);
    assert!(
        w.get::<WarheadPanel>(lever.net, lever.component)
            .unwrap()
            .enabled
    );
    srv.identity_mut(p).unwrap().position = panel.points[1].1;
    w.edit::<Inventory>(p, 19, 1).item = Item(8, 1);
    w.interact_warhead(srv, p, panel.net, 1);
    assert_eq!(w.warhead.last_denied, 3.);
    w.interact_warhead(srv, p, panel.net, 0);
    assert_eq!(w.warhead_state().unwrap().info.start, 0.);
    w.edit::<Inventory>(p, 19, 1).item = Item(9, 2);
    w.interact_warhead(srv, p, panel.net, 1);
    w.interact_warhead(srv, p, panel.net, 0);
    assert_eq!(w.warhead.trigger, Some(p));
    srv.identity_mut(p).unwrap().position = lever.points[0].1;
    w.interact_warhead(srv, p, lever.net, 1);
    assert_eq!(w.warhead_state().unwrap().info.kind, Scenario::Resume);
}

#[tokio::test]
async fn auto_uses_round_time_and_only_warhead_events_can_override_lock() {
    let mut l = facility(
        1,
        GameConfig {
            auto_warhead_start_minutes: 1.,
            auto_warhead_lock: true,
            ..Default::default()
        },
    )
    .await;
    let player = l.players[0];
    let w = &mut l.world;
    let srv = &mut l.server;
    w.force_round_start(srv);
    let lobby = w.lobby.as_ref().unwrap().net_id;
    w.update_warhead(srv);
    assert!(!w.warhead.locked);
    w.edit::<RoundStart>(lobby, 0, 2).timestamp = srv.local_time() - 60.;
    w.update_warhead(srv);
    assert!(w.warhead.locked);
    assert!(w.warhead.automatic_at.is_none());
    w.cancel_warhead(srv, None);
    assert_ne!(w.warhead_state().unwrap().info.start, 0.);
    for (mask, allowed) in [(0x200, false), (0x80, true)] {
        w.sessions.get_mut(&player).unwrap().permissions = mask;
        let result = w
            .round_command(
                srv,
                CommandSender::Player(player),
                "server_event",
                &["detonation_cancel"],
                true,
            )
            .unwrap();
        assert_eq!(result.0, allowed);
        assert_eq!(w.warhead_state().unwrap().info.start == 0., allowed);
        assert!(w.warhead.locked);
    }
}

#[tokio::test]
async fn instant_detonation_kills_only_below_ground_and_counts_once() {
    let mut l = facility(2, Default::default()).await;
    let (below, above) = (l.players[0], l.players[1]);
    l.set_role(below, Role::ClassD);
    l.set_role(above, Role::Scientist);
    let w = &mut l.world;
    let srv = &mut l.server;
    srv.identity_mut(below).unwrap().position = [0., 100., 0.];
    srv.identity_mut(above).unwrap().position = [0., 300., 0.];
    assert_eq!(w.class_list().warhead_kills, -1);
    assert_eq!(
        w.console_command(srv, "/server_event detonation_instant")
            .as_deref(),
        Some("SERVER_EVENT#Warhead will detonate instantly.")
    );
    srv.begin_frame();
    w.update_warhead(srv);
    w.update_warhead(srv);
    assert_eq!(w.class_list().warhead_kills, 1);
    assert_eq!(w.current_role(below).unwrap().role, Role::Spectator);
    assert_eq!(w.current_role(above).unwrap().role, Role::Scientist);
    let (n, c) = w.decon_id.unwrap();
    assert_eq!(w.get::<Decontamination>(n, c).unwrap().status, 1);
    w.force_round_start(srv);
    w.update_warhead_outlines(srv, 60.);
    assert!(!w.sees_outline(below, above));
    w.update_warhead_outlines(srv, 0.01);
    const ADD: &str = "Effects.Outlines.OutlineAddMessage";
    assert_eq!(l.outgoing(below, ADD).iter().map(|m| m.len()).collect::<Vec<_>>(), [73]);
    assert!(l.outgoing(above, ADD).is_empty());
    l.set_role(below, Role::Scp173);
    assert_eq!(l.outgoing(below, ADD).len(), 1);
    assert!(l.world.sees_outline(below, above));
    l.set_role(above, Role::Spectator);
    assert!(!l.world.sees_outline(below, above));
}

#[tokio::test]
async fn deadman_switch_heals_and_locks_the_104_second_scenario() {
    use crate::stats::StatId::Health;
    let mut l = facility(1, Default::default()).await;
    let id = l.players[0];
    l.set_role(id, Role::Scp173);
    let stats = l.world.stats_mut(id);
    stats.set(Health, 1., 0.);
    let expected = stats.max(Health) * 0.15 + 250.;
    l.world.initiate_deadman_switch(&mut l.server, 2);
    assert_eq!(l.world.stats(id).unwrap().cur(Health), expected);
    assert!(l.world.warhead.locked);
    assert_eq!(l.world.warhead_state().unwrap().info.duration(), 104.);
}

#[tokio::test]
async fn warhead_parent_commands_check_permission_lock_and_override_time() {
    let mut l = facility(1, Default::default()).await;
    let id = l.players[0];
    let w = &mut l.world;
    let srv = &mut l.server;
    assert!(
        !w.player_command(srv, CommandSender::Player(id), "wh", &["l"])
            .unwrap()
            .0
    );
    assert!(!w.warhead.locked);
    assert_eq!(
        w.console_command(srv, "/wh lock").unwrap(),
        "WH#Alpha Warhead Lock enabled!"
    );
    w.console_command(srv, "/warhead start");
    assert_eq!(w.warhead_state().unwrap().info.start, 0.);
    w.console_command(srv, "/wh l");
    assert_eq!(
        w.console_command(srv, "/wh st 45.5").unwrap(),
        "WH#Time remaining to detonation set to 45.5 seconds."
    );
    assert!((w.warhead_state().unwrap().info.remaining(srv.local_time()) - 45.5).abs() < 0.01);
    assert_eq!(
        w.console_command(srv, "/warhead status").unwrap(),
        "WARHEAD#Detonation is in progress."
    );
    w.console_command(srv, "/wh stop");
    assert_eq!(w.warhead_state().unwrap().info.start, 0.);
    assert_eq!(
        w.console_command(srv, "/dms set 999").unwrap(),
        "DMS#DMS will now trigger in 240.00s."
    );
    w.console_command(srv, "/dms s 1");
    w.console_command(srv, "/dms toggle");
    w.tick_deadman(srv, 1.);
    assert!(!w.warhead.deadman_active);
    w.tick_deadman(srv, 0.01);
    assert!(w.warhead.deadman_active);
    assert_eq!(
        w.console_command(srv, "/dms g").unwrap(),
        "DMS#DMS is already in progress."
    );
}

#[tokio::test]
async fn a_config_reload_during_the_countdown_updates_the_gate_locks() {
    let mut l = facility(1, Default::default()).await;
    let (w, srv) = (&mut l.world, &mut l.server);
    let gate = w.doors.list.iter().position(|d| d.kind == Kind::Pryable).unwrap();
    let empty = sl_config::YamlConfig::default();
    let config = |lock| sl_config::GameConfig { lock_gates_on_countdown: lock, ..Default::default() };
    w.reload_game_configs(srv, config(true), [&empty; 4]);
    assert_eq!(w.doors.list[gate].vars.locks & lock::WARHEAD, 0);
    w.console_command(srv, "/warhead start");
    for locked in [false, true] {
        w.reload_game_configs(srv, config(locked), [&empty; 4]);
        let vars = &w.doors.list[gate].vars;
        assert_eq!(vars.locks & lock::WARHEAD != 0, locked);
        assert!(vars.target || !locked);
    }
}
