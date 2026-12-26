use super::*;
use crate::{roles::RoleTypeId as Role, stats::StatId, test_support::Lobby, world::World};
use sl_config::GameConfig;
use sl_core::EntityStore;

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

/// Tesla RPCs queued for a player: (net id, function hash, payload).
fn rpcs(l: &mut Lobby, id: u32) -> Vec<(u32, u16, Vec<u8>)> {
    let hashes = [DO_IDLE, DONE_IDLING, PLAY_ANIMATION, INSTANT_BURST].map(function_hash);
    l.outgoing(id, "Mirror.RpcMessage")
        .into_iter()
        .map(|m| {
            (
                u32::from_le_bytes(m[2..6].try_into().unwrap()),
                u16::from_le_bytes([m[7], m[8]]),
                m[13..].to_vec(),
            )
        })
        .filter(|(_, h, _)| hashes.contains(h))
        .collect()
}

fn place(l: &mut Lobby, id: u32, p: [f32; 3]) {
    l.server.identity_mut(id).unwrap().position = p;
}

fn serialize(world: &mut World, n: u32, c: usize, initial: bool) -> Vec<u8> {
    let mut w = NetworkWriter::new();
    world.serialize(n, c, &mut w, initial).unwrap();
    world.clear_changes(n, c);
    w.as_slice().to_vec()
}

#[test]
fn rpc_hashes_match_the_weaved_constants() {
    assert_eq!(function_hash(DO_IDLE), 482546151u32 as u16);
    assert_eq!(function_hash(DONE_IDLING), (-243325925i32) as u16);
    assert_eq!(function_hash(PLAY_ANIMATION), 353132505u32 as u16);
    assert_eq!(function_hash(INSTANT_BURST), (-283039236i32) as u16);
}

#[tokio::test]
async fn seed_one_gates_spawn_with_inactive_time_sync_var() {
    let mut l = facility(0).await;
    assert!(!l.world.teslas.gates.is_empty());
    let (n, c) = (l.world.teslas.gates[0].net_id, l.world.teslas.gates[0].component);
    assert_eq!(serialize(&mut l.world, n, c, true), [0, 0, 0, 0]);
    l.world.set_tesla_inactive(0, 2.5);
    // No SyncObjects, then the SyncVar mask.
    let mut delta = [0u8; 8].to_vec();
    delta.extend(1u64.to_le_bytes());
    delta.extend(2.5f32.to_le_bytes());
    assert_eq!(serialize(&mut l.world, n, c, false), delta);
}

#[tokio::test]
async fn player_in_range_idles_then_bursts_with_windup_and_cooldown() {
    let mut l = facility(2).await;
    let [a, watcher] = [l.players[0], l.players[1]];
    l.set_role(a, Role::ClassD);
    l.set_role(watcher, Role::Spectator);
    let gate = l.world.teslas.gates[0].position;
    let net = l.world.teslas.gates[0].net_id;
    l.drain();

    // Idle ring only: idle RPC once, no burst.
    place(&mut l, a, [gate[0] + 6., gate[1], gate[2]]);
    l.world.update_teslas(&mut l.server, 0.02);
    l.world.update_teslas(&mut l.server, 0.02);
    let got: Vec<_> = rpcs(&mut l, watcher).into_iter().filter(|r| r.0 == net).collect();
    assert_eq!(got, [(net, function_hash(DO_IDLE), vec![])]);

    // Trigger range: one RpcPlayAnimation(PlayerTriggering) for 1.75 s.
    place(&mut l, a, [gate[0] + 1., gate[1], gate[2]]);
    l.world.update_teslas(&mut l.server, 0.02);
    assert!(l.world.teslas.gates[0].in_progress());
    for _ in 0..85 {
        l.world.update_teslas(&mut l.server, 0.02);
    }
    let got: Vec<_> = rpcs(&mut l, watcher).into_iter().filter(|r| r.0 == net).collect();
    assert_eq!(got, [(net, function_hash(PLAY_ANIMATION), vec![1])]);
    for _ in 0..3 {
        l.world.update_teslas(&mut l.server, 0.02);
    }
    let got: Vec<_> = rpcs(&mut l, watcher).into_iter().filter(|r| r.0 == net).collect();
    assert_eq!(got, [(net, function_hash(PLAY_ANIMATION), vec![1])]);

    // Leaving stops the idle loop.
    place(&mut l, a, [gate[0] + 50., gate[1], gate[2]]);
    l.world.update_teslas(&mut l.server, 0.02);
    let got: Vec<_> = rpcs(&mut l, watcher).into_iter().filter(|r| r.0 == net).collect();
    assert_eq!(got, [(net, function_hash(DONE_IDLING), vec![])]);
}

#[tokio::test]
async fn inactive_time_counts_down_and_blocks_triggers() {
    let mut l = facility(1).await;
    let a = l.players[0];
    l.set_role(a, Role::ClassD);
    let gate = l.world.teslas.gates[0].position;
    place(&mut l, a, gate);
    l.world.set_tesla_inactive(0, 0.05);
    l.world.update_teslas(&mut l.server, 0.02);
    l.world.update_teslas(&mut l.server, 0.02);
    assert!(!l.world.teslas.gates[0].in_progress());
    l.world.update_teslas(&mut l.server, 0.02);
    l.world.update_teslas(&mut l.server, 0.02);
    assert!(l.world.teslas.gates[0].in_progress());
}

#[tokio::test]
async fn non_triggering_roles() {
    let mut l = facility(2).await;
    let [scp079, spec] = [l.players[0], l.players[1]];
    l.set_role(scp079, Role::Scp079);
    l.set_role(spec, Role::Spectator);
    let gate = l.world.teslas.gates[0].position;
    place(&mut l, scp079, gate);
    place(&mut l, spec, gate);
    l.world.update_teslas(&mut l.server, 0.02);
    assert!(!l.world.teslas.gates[0].in_progress());
    assert!(!l.world.teslas.gates[0].idling);
}

#[tokio::test]
async fn hit_message_checks_gate_and_distance_then_deals_tesla_damage() {
    let mut l = facility(1).await;
    let a = l.players[0];
    l.set_role(a, Role::ClassD);
    let gate = &l.world.teslas.gates[0];
    let (net, c, pos) = (gate.net_id, gate.component as u8, gate.position);
    let reference = |net_id, component_index| Some(sl_mirror::NetworkBehaviourRef { net_id, component_index });

    l.world.receive_tesla_hit(&mut l.server, a, reference(net, c + 1), 1);
    l.world.receive_tesla_hit(&mut l.server, a, None, 1);
    place(&mut l, a, [pos[0] + SIZE_OF_TRIGGER * 2.2 + 0.5, pos[1], pos[2]]);
    l.world.receive_tesla_hit(&mut l.server, a, reference(net, c), 1);
    assert_eq!(l.world.stats(a).unwrap().cur(StatId::Health), 100.);

    place(&mut l, a, pos);
    l.world.receive_tesla_hit(&mut l.server, a, reference(net, c), 1);
    assert!(!l.world.current_role(a).unwrap().role.is_alive());
}
