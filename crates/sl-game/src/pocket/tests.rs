use super::*;
use crate::test_support::Lobby;

async fn lobby(count: usize) -> Lobby {
    let mut l = Lobby::new(count, Default::default()).await;
    l.world.generate_layout(&mut l.server, 1);
    l
}

#[tokio::test]
async fn teleports_spawn_and_randomize_two_exits() {
    let mut l = lobby(1).await;
    let w = &mut l.world;
    assert_eq!(w.pocket.teleports.len(), 8);
    let origin = w.pocket_origin().unwrap();
    assert!(w.in_pocket(origin));
    assert!(w.pocket.teleports.iter().all(|t| w.in_pocket(t.position)));
    for _ in 0..20 {
        w.randomize_teleports();
        assert_eq!(w.pocket.teleports.iter().filter(|t| t.exit).count(), 2);
    }
    w.auth.config.pd_exit_count = 20;
    w.randomize_teleports();
    assert!(w.pocket.teleports.iter().all(|t| t.exit));
}

#[tokio::test]
async fn capture_decay_and_killer_exit() {
    let mut l = lobby(1).await;
    let id = l.players[0];
    l.set_role(id, Role::ClassD);
    let start = l.server.identity(id).unwrap().position;
    let (w, srv) = (&mut l.world, &mut l.server);
    w.enable_pocket_corroding(id);
    w.update_pocket(srv, 0.);
    let origin = w.pocket_origin().unwrap();
    let p = srv.identity(id).unwrap().position;
    assert!((p[1] - (origin[1] + SPAWN_HEIGHT_OFFSET)).abs() < 0.01);
    assert_eq!(w.pocket.capture[&id], start);
    let hp = |w: &World| w.stats(id).unwrap().cur(crate::stats::StatId::Health);
    let full = hp(w);
    w.update_pocket(srv, 1.);
    assert!((full - hp(w) - 1.).abs() < 1e-3);
    w.update_pocket(srv, 1.);
    assert!((full - hp(w) - 2.15).abs() < 1e-3);
    // Every teleport kills while none is an exit.
    for t in &mut w.pocket.teleports {
        t.exit = false;
    }
    let tp = w.pocket.teleports[0].position;
    srv.identity_mut(id).unwrap().position = tp;
    w.update_pocket(srv, 0.);
    assert!(!w.current_role(id).unwrap().role.is_alive());
}

#[tokio::test]
async fn exit_teleport_escapes_with_effects() {
    let mut l = lobby(1).await;
    let id = l.players[0];
    l.set_role(id, Role::Scientist);
    let (w, srv) = (&mut l.world, &mut l.server);
    w.enable_pocket_corroding(id);
    w.enable_corroding(id, Footprint::default(), 20.);
    w.update_pocket(srv, 1.5);
    for t in &mut w.pocket.teleports {
        t.exit = true;
    }
    let tp = w.pocket.teleports[3].position;
    srv.identity_mut(id).unwrap().position = tp;
    w.update_pocket(srv, 0.);
    assert!(w.current_role(id).unwrap().role.is_alive());
    let p = srv.identity(id).unwrap().position;
    assert!(!w.in_pocket(p));
    assert_eq!(w.effect_intensity(id, POCKET_CORRODING), 0);
    assert_eq!(w.effect_intensity(id, CORRODING), 0);
    assert_ne!(w.effect_intensity(id, TRAUMATIZED), 0);
    assert_ne!(w.effect_intensity(id, DISABLED), 0);
    assert_eq!(w.pocket.teleports.iter().filter(|t| t.exit).count(), 2);
}

#[tokio::test]
async fn remote_admin_pocket_commands() {
    let mut l = lobby(1).await;
    let (w, srv) = (&mut l.world, &mut l.server);
    let cmd = |w: &mut World, srv: &mut Server, c: &str, args: &[&str]| {
        w.player_command(srv, crate::round::CommandSender::Console, c, args).unwrap()
    };
    assert_eq!(cmd(w, srv, "106debug", &["on"]), (true, "Pocket Dimension debug set to enabled!".into()));
    assert!(w.pocket.debug);
    assert_eq!(cmd(w, srv, "pddebug", &[]), (true, "Pocket Dimension debug is now disabled!".into()));
    assert!(!cmd(w, srv, "pd", &[]).0);
}

#[test]
fn trigger_shape_and_rarity() {
    assert!(touches([0., 0., 0.], [2.5, 0., 0.], (0.9, 0.36, 0.)));
    assert!(!touches([0., 0., 0.], [2.6, 0., 0.], (0.9, 0.36, 0.)));
    assert!(touches([0., 2.6, 0.], [0., 0., 0.], (0.9, 0.36, 0.)));
    let rarity = |k| crate::inventory::template(k).unwrap().pocket_rarity();
    use crate::inventory::ItemType;
    assert_eq!(rarity(ItemType::KeycardJanitor), 0);
    assert_eq!(rarity(ItemType::MicroHID), 2);
}

#[tokio::test]
async fn exit_candidates_exclude_doors_linked_to_forbidden_rooms() {
    let l = lobby(1).await;
    let w = &l.world;
    let mut checked = 0;
    for zone in [1, 2, 3, 4] {
        for (position, _) in w.pocket_exit_poses(zone) {
            let [x, y, z] = position;
            for at in [[x + 1., y, z], [x - 1., y, z], [x, y, z + 1.], [x, y, z - 1.]] {
                let Some(room) = w.layout.room_at(at) else {
                    continue;
                };
                assert!(!matches!(w.layout.room_name(room), 1 | 3 | 4 | 13 | 18 | 25));
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}

#[tokio::test]
async fn exits_include_connections_without_doors() {
    let l = lobby(1).await;
    let w = &l.world;
    let doors: Vec<Vec3> = w.doors.list.iter().map(|d| d.position.coords.into()).collect();
    let mut open = 0;
    for zone in 1..=3 {
        let poses = w.pocket_exit_poses(zone);
        for (i, (position, forward)) in poses.iter().enumerate() {
            open += usize::from(doors.iter().all(|&d| sqr(d, *position) > 1.));
            assert!((sqr(*forward, [0.; 3]) - 1.).abs() < 1e-3);
            // DuplicatePreventer: a door shares the pose of its connection.
            assert!(poses[..i].iter().all(|p| sqr(p.0, *position) > 1e-6), "{position:?}");
        }
    }
    assert!(open > 10, "{open}");
}
