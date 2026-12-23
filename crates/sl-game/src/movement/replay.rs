//! Encoded client Update samples and actual Mirror output from a live World.
use super::{tests::outgoing, *};
use crate::Game;
use rapier3d::prelude::ColliderBuilder;
use sl_netlib::{NetConfig, NetManager};

struct Replay {
    world: World,
    server: Server,
    player: u32,
    start: [f32; 3],
}

impl Replay {
    async fn new() -> Self {
        let (net, _events) = NetManager::start(NetConfig {
            port: 0,
            bind_v4: std::net::Ipv4Addr::LOCALHOST,
            bind_v6: None,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut server = Server::new(net, Default::default());
        let mut world = World::new(
            sl_config::GameConfig {
                online_mode: false,
                ..Default::default()
            },
            Default::default(),
            Default::default(),
        );
        world.layout = crate::layout::Layout::generate(1);
        server.on_transport_connected(0, "127.0.0.1:2222".parse().unwrap(), &mut world);
        world.on_add_player(&mut server, 1);
        let player = server.connection(1).unwrap().identity.unwrap();
        let start = world.layout.absolute(32, [0.; 3]).unwrap();
        let [x, y, z] = start;
        let scene = &mut world.layout.scene;
        // A server-only wall deliberately disagrees with the simulated client path.
        for (center, half) in [
            ([x, y - 1.46, z], [50., 0.5, 50.]),
            ([x + 1., y, z], [0.1, 3., 2.]),
        ] {
            scene.colliders.insert(
                ColliderBuilder::cuboid(half[0], half[1], half[2])
                    .translation(center.into())
                    .user_data(2),
            );
        }
        scene.queries.update(&scene.colliders);
        Self {
            world,
            server,
            player,
            start,
        }
    }
    fn spawn(&mut self, role: Role, height: f32) {
        self.spawn_at(role, [0., height, 0.]);
    }
    fn spawn_at(&mut self, role: Role, relative: [f32; 3]) {
        self.world.server_set_role(
            &mut self.server,
            self.player,
            PlayerRoleManager {
                role,
                point: SpawnPoint {
                    waypoint: 32,
                    relative,
                    yaw: 0.,
                },
                ..Default::default()
            },
        );
    }
    fn tick(&mut self, dt: f32, relative: [f32; 3], state: u8, jump: bool) -> Vec<Vec<u8>> {
        self.send(relative, state, jump);
        self.world.update_movement(&mut self.server, dt);
        outgoing(&mut self.server, 1, OVERRIDE)
    }
    fn send(&mut self, relative: [f32; 3], state: u8, jump: bool) {
        let mut sample = NetworkWriter::new();
        Sample {
            waypoint: 32,
            relative: relative.map(|x| (x * 256.) as i16),
            look: [0, 32768],
        }
        .write(&mut sample, Sample::default(), state, jump);
        let input =
            message_id("PlayerRoles.FirstPersonControl.NetworkMessages.FpcFromClientMessage");
        self.world
            .on_message(
                &mut self.server,
                1,
                input,
                &mut NetworkReader::new(sample.as_slice()),
            )
            .unwrap();
    }
    fn pos(&self) -> [f32; 3] {
        let p = self.server.identity(self.player).unwrap().position;
        std::array::from_fn(|i| p[i] - self.start[i])
    }
}
impl Drop for Replay {
    fn drop(&mut self) {
        self.server.net().stop();
    }
}

#[tokio::test]
async fn ordinary_traces_keep_swept_pose_without_false_overrides() {
    let mut r = Replay::new().await;
    let speeds = crate::layout::settings(Role::ClassD).unwrap().speeds;
    // HczServers lower stair flight, sharedassets2 root 401866. Its inclined
    // box is centred at (-1.437, -3.435, -5.602), rotated -37.7 degrees.
    // Compute an independent path along the tread plane, offset by the
    // controller's lower sphere, without sampling the server motor.
    let stairs = |s: f32| {
        let (sin, cos) = 37.7_f32.to_radians().sin_cos();
        let offset = 0.295 / 2. + 0.36 + 0.06;
        [
            -1.437 + sin * offset - s * cos,
            -3.435 + cos * offset + 0.54 + s * sin,
            -5.602,
        ]
    };
    for path in ["jump", "fall", "sprint", "upstairs", "downstairs"] {
        if path == "upstairs" {
            r.world.layout.scene = crate::layout::geometry::Scene::room(401866, r.start);
        }
        let sample = |t: f32| match path {
            "upstairs" => stairs(-1.4 + (speeds[2] * t).min(3.5)),
            "downstairs" => stairs(2.1 - (speeds[2] * t).min(3.5)),
            "jump" => [
                0.,
                (speeds[4] * t - 9.8 * t * t).max(0.),
                speeds[2] * t.min(1.5),
            ],
            "fall" => [0., (4. - 9.8 * t * t).max(0.), 0.],
            _ => [0., 0., speeds[3] * t.min(5.5)],
        };
        let duration = if path == "sprint" { 6 } else { 2 };
        for (fps, hz) in [(30, 60), (60, 20), (120, 30)] {
            r.spawn_at(Role::ClassD, sample(0.));
            // FirstPersonMovementModule sends every client Update. Vary latency
            // by frame so some updates arrive out of order, or in the same tick.
            let mut packets: Vec<_> = (1..=fps * duration)
                .map(|frame| {
                    let t = frame as f32 / fps as f32;
                    let latency = [0.023, 0.031, 0.064, 0.017, 0.027][frame % 5];
                    (t + latency, frame, sample(t))
                })
                .collect();
            packets.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!(packets.windows(2).any(|p| p[0].1 > p[1].1));
            let mut arrivals = packets.into_iter().peekable();
            let dt = 1. / hz as f32;
            for tick in 1..=hz * (duration + 1) {
                while arrivals.peek().is_some_and(|p| p.0 <= tick as f32 * dt) {
                    let (_, frame, pos) = arrivals.next().unwrap();
                    r.send(
                        pos,
                        if path == "sprint" { 3 } else { 2 },
                        path == "jump" && frame == 1,
                    );
                }
                r.world.update_movement(&mut r.server, dt);
                assert!(
                    outgoing(&mut r.server, 1, OVERRIDE).is_empty(),
                    "{path} {fps}/{hz} tick {tick} {:?}",
                    r.pos()
                );
            }
            let end = sample(duration as f32);
            assert!(
                r.pos().iter().zip(end).all(|(a, b)| (a - b).abs() < 0.08),
                "{path} {fps}/{hz} {:?} vs {end:?}",
                r.pos()
            );
            assert!(r.world.movement.motors[&r.player].grounded);
        }
    }
}

#[tokio::test]
async fn implausible_reports_send_the_resolved_pose() {
    let mut r = Replay::new().await;
    let dt = 1. / 60.;
    for path in [
        "rise", "drop", "speed", "jump", "wall", "descent", "diagonal",
    ] {
        r.spawn(Role::ClassD, 0.);
        for _ in 0..90 {
            assert!(r.tick(dt, [0.; 3], 2, false).is_empty());
        }
        let mut corrected = false;
        for frame in 1..=120 {
            let t = frame as f32 * dt;
            let p = match path {
                "wall" => [(3. * t).min(1.4), 0., 0.],
                "descent" => [0., -t * t, 0.],
                "diagonal" => [0., 1.5 * t, 2. * t],
                "speed" => [16. * t, 0., 0.],
                "drop" => [0., -4., 0.],
                "jump" => [0., 6. * t, 0.],
                _ => [0., 2. * t, 0.],
            };
            let packets = r.tick(dt, p, 2, path == "jump" && frame == 1);
            if packets.is_empty() {
                continue;
            }
            let mut expected = NetworkWriter::new();
            expected.write_u16(message_id(OVERRIDE));
            r.world
                .layout
                .relative(r.server.identity(r.player).unwrap().position, 0.)
                .unwrap()
                .write_position(&mut expected);
            assert_eq!(packets, [expected.into_vec()]);
            corrected = true;
            break;
        }
        assert!(corrected, "{path}");
    }
}

#[tokio::test]
async fn live_effects_charge_and_shared_damage() {
    let mut r = Replay::new().await;
    r.spawn(Role::ClassD, 0.);
    let id = r.player;
    r.world
        .set_movement_effect(id, MovementEffect::MovementBoost, 20);
    r.world
        .set_movement_effect(id, MovementEffect::Lightweight, 50);
    r.world.set_inventory_sprint_lock(id, true);
    assert!(r.tick(0.02, [0., 0.14, 0.], 3, true).is_empty());
    let motor = &r.world.movement.motors[&id];
    assert_eq!(motor.state, 2);
    assert!((motor.speed() - 4.68).abs() < 0.01);
    assert!(r.pos()[1] > 0.13);
    r.world
        .set_movement_effect(id, MovementEffect::MovementBoost, 0);
    r.world
        .set_movement_effect(id, MovementEffect::Lightweight, 0);
    r.spawn(Role::Scp096, 0.075);
    let command = |r: &mut Replay, index| {
        let msg = message_id("PlayerRoles.Subroutines.SubroutineMessage");
        r.world
            .on_message(
                &mut r.server,
                1,
                msg,
                &mut NetworkReader::new(&[index, 1, Role::Scp096 as u8, 0]),
            )
            .unwrap();
    };
    command(&mut r, 5);
    assert_eq!(
        r.world.movement.motors[&id].effects.scp096,
        Scp096State::Calm
    );
    r.world.enable_rage_input(&mut r.server, id);
    command(&mut r, 8);
    for _ in 0..123 {
        r.world.update_movement(&mut r.server, 0.05);
    }
    assert_eq!(
        r.world.movement.motors[&id].effects.scp096,
        Scp096State::Enraged
    );
    command(&mut r, 5);
    let before = r.pos();
    r.tick(0.02, [-0.2, 0.075, 0.], 2, false);
    let after = r.pos();
    assert!(
        (after[2] - before[2] - 0.37).abs() < 0.005,
        "{before:?} {after:?}"
    );
    assert!((after[0] - before[0]).abs() < 0.005);
    r.spawn(Role::ClassD, 0.);
    use crate::damage::{translations, DamageHandler};
    let handler = DamageHandler::universal(20., translations::UNKNOWN);
    assert!(r.world.deal_damage(&mut r.server, id, handler));
    assert_eq!(
        r.world
            .stats(id)
            .unwrap()
            .cur(crate::stats::StatId::Health),
        80.
    );
    let victim = *r.world.current_role(id).unwrap();
    assert!(r.world.fall_damage(&mut r.server, id, 90.));
    assert_eq!(r.world.current_role(id).unwrap().role, Role::Spectator);
    let fall = "PlayerRoles.FirstPersonControl.NetworkMessages.FpcFallDamageMessage";
    let mut sound = NetworkWriter::new();
    sound.write_u16(message_id(fall));
    sound.write_u8(0);
    victim.point.write_position(&mut sound);
    sound.write_i8(victim.role as i8);
    assert_eq!(outgoing(&mut r.server, 1, fall), [sound.into_vec()]);
}

#[tokio::test]
async fn resolved_fall_hits_once_even_if_the_client_stays_aloft() {
    let mut r = Replay::new().await;
    r.spawn(Role::ClassD, 0.);
    let id = r.player;
    // Wait out spawn immunity, then remove the floor and place a landing below.
    for _ in 0..160 {
        r.world.update_movement(&mut r.server, 1. / 60.);
    }
    let scene = &mut r.world.layout.scene;
    let [x, y, z] = r.start;
    *scene = Default::default();
    scene.colliders.insert(
        ColliderBuilder::cuboid(10., 0.5, 10.)
            .translation([x, y - 8.46, z].into())
            .user_data(2),
    );
    scene.queries.update(&scene.colliders);
    let fall = "PlayerRoles.FirstPersonControl.NetworkMessages.FpcFallDamageMessage";
    let mut sounds = 0;
    for _ in 0..100 {
        r.world.apply_input(
            id,
            Input {
                position: Some((32, [0.; 3])),
                jump: false,
                state: 2,
                look: None,
            },
        );
        r.world.update_movement(&mut r.server, 1. / 60.);
        sounds += outgoing(&mut r.server, 1, fall).len();
    }
    assert_eq!(sounds, 1);
    assert!((r.pos()[1] + 7.).abs() < 0.01);
    assert!(r.world.movement.motors[&id].grounded);
    let health = r
        .world
        
            .stats(id)
            .unwrap()
            .cur(crate::stats::StatId::Health);
    assert!(health > 0. && health < 100.);
}

#[tokio::test]
async fn valid_targets_are_speed_limited_and_rejections_use_the_override_cooldown() {
    let mut r = Replay::new().await;
    let dt = 0.05;
    for (state, speed) in [(1, 2.3), (2, 3.9), (3, 5.4)] {
        r.spawn(Role::ClassD, 0.);
        for _ in 0..10 {
            assert!(r.tick(dt, [0.; 3], state, false).is_empty());
        }
        // A burst after a stall gives the motor a valid but distant destination.
        // It may only travel MaxMovementSpeed * deltaTime, even on the first tick.
        let target = [0., 0., speed + 0.45];
        assert!(r.tick(dt, target, state, false).is_empty());
        assert!(
            (r.pos()[2] - speed * dt).abs() < 0.002,
            "{state}: {:?}",
            r.pos()
        );
        let far = [0., 0., r.pos()[2] + speed + 0.55];
        assert_eq!(r.tick(dt, far, state, false).len(), 1);
        for _ in 0..7 {
            assert!(r.tick(dt, far, state, false).is_empty());
        }
    }
}

#[tokio::test]
async fn reliable_channel_stalls_do_not_trigger_overrides() {
    // FpcFromClientMessage travels on Mirror's reliable channel, so jitter
    // arrives as head-of-line stalls followed by a burst, never reordered.
    let speeds = crate::layout::settings(Role::ClassD).unwrap().speeds;
    for (state, speed, stall) in [
        (3u8, speeds[3], 0.12f32),
        (3, speeds[3], 0.25),
        (2, speeds[2], 0.15),
        (2, speeds[2], 0.25),
    ] {
        let mut r = Replay::new().await;
        let [x, y, z] = r.start;
        let scene = &mut r.world.layout.scene;
        *scene = Default::default();
        scene.colliders.insert(
            ColliderBuilder::cuboid(50., 0.5, 50.)
                .translation([x, y - 1.46, z].into())
                .user_data(2),
        );
        scene.queries.update(&scene.colliders);
        r.spawn(Role::ClassD, 0.);
        let dt = 1. / 60.;
        for _ in 0..30 {
            r.tick(dt, [0.; 3], 2, false);
        }
        // 60 fps client, 30 ms latency, one stall starting at t = 0.5 s.
        let mut queue: Vec<(f32, [f32; 3])> = (1..=180)
            .map(|frame| {
                let t = frame as f32 / 60.;
                let arrive = if (0.5..0.5 + stall).contains(&t) {
                    0.5 + stall + 0.03
                } else {
                    t + 0.03
                };
                (arrive, [0., 0., speed * t.min(2.5)])
            })
            .collect();
        let mut overrides = 0;
        for tick in 1..=240 {
            let now = tick as f32 * dt + 1e-6;
            let split = queue.partition_point(|q| q.0 <= now);
            for (_, p) in queue.drain(..split).collect::<Vec<_>>() {
                r.send(p, state, false);
            }
            r.world.update_movement(&mut r.server, dt);
            overrides += outgoing(&mut r.server, 1, OVERRIDE).len();
        }
        assert_eq!(overrides, 0, "state {state}, stall {stall} s");
        let end = r.pos();
        assert!((end[2] - speed * 2.5).abs() < 0.5, "capsule caught up: {end:?}");
    }
}

#[tokio::test]
async fn one_stale_target_does_not_trigger_repeated_collision_validation() {
    let mut r = Replay::new().await;
    r.spawn(Role::ClassD, 0.);
    r.send([1.4, 0., 0.], 2, false);
    for _ in 0..90 {
        r.world.update_movement(&mut r.server, 1. / 60.);
    }
    assert!(outgoing(&mut r.server, 1, OVERRIDE).is_empty());
    assert!((0.45..0.51).contains(&r.pos()[0]));
}

#[tokio::test]
async fn correction_uses_the_pose_before_gravity_moves_the_controller() {
    let mut r = Replay::new().await;
    r.spawn(Role::ClassD, 0.);
    for _ in 0..30 {
        r.tick(1. / 60., [0.; 3], 2, false);
    }
    r.tick(1. / 60., [0.; 3], 2, true);
    let point = r.world.current_role(r.player).unwrap().point;
    let before = r.pos();
    let packets = r.tick(1. / 60., [0., 0., 8.], 2, false);
    let mut expected = NetworkWriter::new();
    expected.write_u16(message_id(OVERRIDE));
    point.write_position(&mut expected);
    assert_eq!(packets, [expected.into_vec()]);
    assert!(r.pos()[1] > before[1]);
}

#[tokio::test]
async fn long_frame_caps_motion_but_expires_the_override_cooldown() {
    let mut r = Replay::new().await;
    r.spawn(Role::ClassD, 0.);
    assert!(r.tick(2.5, [0., 0., 3.], 2, false).is_empty());
    assert!((r.pos()[2] - 1.3).abs() < 0.001);
    assert_eq!(r.tick(0.01, [0., 0., 10.], 2, false).len(), 1);
}
