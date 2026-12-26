use super::*;
use crate::{roles::RoleTypeId as Role, stats::StatId, test_support::Lobby};
use sl_config::GameConfig;

async fn facility(count: usize) -> Lobby {
    let mut l = Lobby::new(
        count,
        GameConfig {
            map_seed: 1,
            ..Default::default()
        },
    )
    .await;
    l.world.spawn_host(&mut l.server);
    l.server.begin_frame();
    l.world.force_round_start(&mut l.server);
    l.drain();
    l
}

#[tokio::test]
async fn phases_use_strict_thresholds_and_announce_even_the_silent_step() {
    let mut l = facility(1).await;
    let player = l.players[0];
    for (i, time) in [42., 240., 438., 636., 666., 675., 705.]
        .into_iter()
        .enumerate()
    {
        l.world.decon.elapsed = time;
        l.world.update_decon(&mut l.server, 0.);
        assert_eq!(l.world.decon.phase, i);
        assert_eq!(l.world.decon_status(), 0);
        l.world.update_decon(&mut l.server, 0.01);
        let announcements = l.outgoing(player, ANNOUNCEMENT);
        assert_eq!(announcements.len(), 1);
        assert_eq!(&announcements[0][2..], &(i as i32).to_le_bytes());
        if i == 5 {
            assert!(l.world.doors.list.iter().any(|d| d.vars.locks & 0x20 != 0));
        }
    }
    assert_eq!(l.world.decon_status(), ACTIVE);
    assert!(l.world.doors.list.iter().any(|d| d.vars.locks & LOCK != 0));
    assert!(l.world.doors.list.iter().all(|d| d.vars.locks & 0x20 == 0));
    l.world.update_decon(&mut l.server, 1.);
    assert!(l.outgoing(player, ANNOUNCEMENT).is_empty());
    l.world.disable_decon(&mut l.server);
    assert_eq!(l.world.decon_status(), DISABLED);
    assert!(l.world.doors.list.iter().all(|d| d.vars.locks & LOCK == 0));
}

#[tokio::test]
async fn subtitle_scope_includes_spectators_and_final_is_global() {
    let mut l = facility(3).await;
    let [inside, outside, spec] = [l.players[0], l.players[1], l.players[2]];
    l.set_role(inside, Role::ClassD);
    l.set_role(outside, Role::Scientist);
    l.set_role(spec, Role::Spectator);
    l.world.spectate(spec, inside);
    l.server.identity_mut(inside).unwrap().position = l.world.layout.spawn(Role::ClassD).unwrap().0;
    l.server.identity_mut(outside).unwrap().position = [0., 300., 0.];
    l.drain();
    l.world.update_decon(&mut l.server, 43.);
    for id in [inside, spec] {
        let messages = l.outgoing(id, "Subtitles.SubtitleMessage");
        assert_eq!(&messages[0][2..], &[1, 1, 1, 0, 19]);
    }
    assert!(l.outgoing(outside, "Subtitles.SubtitleMessage").is_empty());
    l.world.decon.phase = 6;
    l.world.update_decon(&mut l.server, 700.);
    let messages = l.outgoing(outside, "Subtitles.SubtitleMessage");
    assert_eq!(&messages[0][2..], &[1, 1, 1, 0, 23]);
}

#[tokio::test]
async fn gas_ticks_scale_reset_on_exit_and_warhead_disables_it() {
    let mut l = facility(1).await;
    let id = l.players[0];
    l.set_role(id, Role::ClassD);
    let zone = l.world.layout.spawn(Role::ClassD).unwrap().0;
    let srv = &mut l.server;
    let w = &mut l.world;
    srv.identity_mut(id).unwrap().position = zone;
    w.override_decon(srv, ACTIVE);
    w.update_decon(srv, 0.);
    assert_eq!(
        w.get::<PlayerEffectsController>(id, 2).unwrap().values[DECONTAMINATING],
        1
    );
    for (dt, hp) in [(0.5, 100.), (0.5, 90.), (1., 75.)] {
        w.update_decon(srv, dt);
        assert_eq!(w.stats(id).unwrap().cur(StatId::Health), hp);
    }
    srv.identity_mut(id).unwrap().position = [0., 300., 0.];
    w.update_decon(srv, 1.);
    assert_eq!(
        w.get::<PlayerEffectsController>(id, 2).unwrap().values[DECONTAMINATING],
        0
    );
    srv.identity_mut(id).unwrap().position = zone;
    w.update_decon(srv, 0.);
    w.update_decon(srv, 1.);
    assert_eq!(w.stats(id).unwrap().cur(StatId::Health), 65.);
    for _ in 0..4 {
        w.update_decon(srv, 1.);
    }
    assert_eq!(w.current_role(id).unwrap().role, Role::Spectator);
    w.warhead_command(srv, "DETONATION_INSTANT");
    srv.begin_frame();
    w.update_warhead(srv);
    assert_eq!(w.decon_status(), DISABLED);
}

#[tokio::test]
async fn commands_pause_resume_and_send_actual_seconds() {
    let mut l = facility(1).await;
    let id = l.players[0];
    assert!(l.world.decon_command(&mut l.server, &["off"]).0);
    assert!(!l.world.decon_command(&mut l.server, &["settime", "42"]).0);
    l.world.update_decon(&mut l.server, 120.);
    assert_eq!(l.world.decon.elapsed, 0.);
    assert_eq!(
        l.world
            .console_command(&mut l.server, "/decont on")
            .as_deref(),
        Some("DECONT#Decontamination has been enabled.")
    );
    l.drain();
    assert!(
        l.world
            .decon_command(&mut l.server, &["settime", "583.5"])
            .0
    );
    let messages = l.outgoing(id, ELAPSED);
    assert_eq!(&messages[0][2..], &583.5f32.to_le_bytes());
    l.world.update_decon(&mut l.server, 0.);
    assert_eq!(l.world.decon.phase, 1);
    l.world.update_decon(&mut l.server, 0.);
    assert_eq!(l.world.decon.phase, 2);
}

#[tokio::test]
async fn a_forced_decontamination_is_logged_too() {
    let mut l = facility(1).await;
    l.world.take_server_logs();
    l.world.console_command(&mut l.server, "/decontamination force");
    assert_eq!(l.world.decon_status(), ACTIVE);
    let logs = l.world.take_server_logs();
    assert!(logs.iter().any(|o| format!("{o:?}").contains("Decontamination started.")));
}
