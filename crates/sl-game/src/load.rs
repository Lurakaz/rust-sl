//! The cost of a frame with clients, which the dummies of tools/bench don't have:
//! `cargo test -p sl-game --release hundred_clients -- --ignored --nocapture`.
use crate::{
    roles::{PlayerRoleManager, RoleTypeId as Role},
    test_support::Lobby,
    Game,
};
use std::time::{Duration, Instant};

#[tokio::test]
#[ignore = "a measurement"]
async fn a_hundred_clients() {
    const ROLES: [Role; 10] = [
        Role::ClassD, Role::Scientist, Role::FacilityGuard, Role::ClassD, Role::NtfSergeant,
        Role::ChaosRifleman, Role::Scp049, Role::ClassD, Role::Scp939, Role::Scientist,
    ];
    const FRAME: f32 = 1. / 60.;
    let count = std::env::var("PLAYERS").ok().and_then(|n| n.parse().ok()).unwrap_or(100);
    let seconds = std::env::var("SECONDS").ok().and_then(|n| n.parse().ok()).unwrap_or(10.);
    let config = sl_config::GameConfig { max_players: 200, map_seed: 1, ..Default::default() };
    let mut l = Lobby::new(count, config).await;
    l.world.spawn_host(&mut l.server);
    for (i, id) in l.players.clone().into_iter().enumerate() {
        let conn = l.conn(id);
        l.server.connection_mut(conn).unwrap().is_ready = true;
        let role = ROLES[i % ROLES.len()];
        let (_, point) = l.world.layout.spawn(role).unwrap();
        l.world.server_set_role(&mut l.server, id, PlayerRoleManager { role, point, ..Default::default() });
    }
    l.drain();
    let mut spent: [Vec<Duration>; 3] = Default::default();
    let (mut frames, mut bytes) = (0_u32, 0);
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < seconds {
        let due = start + Duration::from_secs_f32(frames as f32 * FRAME);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let began = Instant::now();
        l.server.begin_frame();
        for (i, id) in l.players.clone().into_iter().enumerate() {
            // Everyone walks in a circle, reporting positions a client could.
            let angle = frames as f32 * 0.02 + i as f32;
            let [x, y, z] = l.server.identity(id).unwrap().position;
            l.walk(id, [x + angle.sin() * 0.07, y, z + angle.cos() * 0.07], 2, frames % 90 == i as u32 % 90);
        }
        let received = Instant::now();
        l.world.update(&mut l.server, FRAME);
        let updated = Instant::now();
        l.server.late_update(&mut l.world);
        let sent = Instant::now();
        for (all, time) in spent.iter_mut().zip([received - began, updated - received, sent - updated]) {
            all.push(time);
        }
        frames += 1;
        for id in l.players.clone() {
            let conn = l.conn(id);
            while let Some(batch) = l.server.pop_outgoing(conn, sl_core::RELIABLE) {
                bytes += batch.len();
            }
        }
    }
    eprintln!("{count} clients, {frames} frames, {:.0} kB/s each", bytes as f32 / 1000. / seconds / count as f32);
    for (name, mut all) in ["receive", "update", "send"].into_iter().zip(spent) {
        let first = all[0];
        all.sort_unstable();
        let at = |share: f32| all[((all.len() - 1) as f32 * share) as usize];
        eprintln!("{name}: median {:.2?}, p95 {:.2?}, worst {:.2?}, first {first:.2?}", at(0.5), at(0.95), at(1.));
    }
}
