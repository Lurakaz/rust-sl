use super::*;
use crate::{
    damage::Kind as Cause,
    inventory::{search::Request, search::Session},
    layout::geometry::{ATTACK, SCP_VISION},
    roles::RoleTypeId as Role,
    test_support::Lobby,
    Game,
};
use sl_core::EntityStore;
use sl_mirror::{messages::RpcMessage, NetworkMessage, NetworkReader};

async fn admin(count: usize) -> (Lobby, u32) {
    let mut l = Lobby::new(count, Default::default()).await;
    let a = l.players[0];
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << FACILITY_MANAGEMENT;
    l.set_role(a, Role::Tutorial);
    (l, a)
}
fn run(l: &mut Lobby, id: u32, command: &str) -> (bool, String) {
    let mut tokens = command.split(' ');
    let name = tokens.next().unwrap();
    let args: Vec<_> = tokens.collect();
    l.world.player_command(&mut l.server, CommandSender::Player(id), name, &args).unwrap()
}
/// Runs `spawntoy` and returns the net id from its reply.
fn spawn(l: &mut Lobby, id: u32, args: &str) -> u32 {
    let (ok, text) = run(l, id, &format!("spawntoy {args}"));
    assert!(ok, "{text}");
    text.split("DESTROYTOY ").nth(1).unwrap().split('"').next().unwrap().parse().unwrap()
}
fn payload(l: &mut Lobby, net: u32, initial: bool) -> Vec<u8> {
    let mut w = NetworkWriter::new();
    l.world.serialize(net, 0, &mut w, initial).unwrap();
    w.as_slice().to_vec()
}
fn rpcs(l: &mut Lobby, id: u32, name: &str) -> Vec<Vec<u8>> {
    let raw = l.outgoing(id, RpcMessage::FULL_NAME);
    let messages = raw.iter().filter_map(|m| RpcMessage::unpack(&mut NetworkReader::new(m)).ok());
    messages.filter(|m| m.function_hash == function_hash(name)).map(|m| m.payload.unwrap().to_vec()).collect()
}

#[tokio::test]
async fn commands_list_place_and_destroy_toys() {
    let (mut l, a) = admin(1).await;
    let list = run(&mut l, a, "spawntoy").1;
    assert!(list.starts_with("List of toys:\n- CameraEzArm\n- CameraEz\n- CameraHcz"), "{list}");
    assert_eq!(list.lines().count(), 16);
    assert_eq!(run(&mut l, a, "spawntoy duck"), (false, "Toy \"duck\" not found!".into()));
    assert_eq!(run(&mut l, a, "destroytoy x").1, "Failed to parse NetID of the toy to destroy.");
    assert_eq!(run(&mut l, a, "destroytoy 1").1, "1 is not a valid toy NetID.");
    for asset in ORDER {
        let net = spawn(&mut l, a, &command_name(asset).to_uppercase());
        assert_eq!(l.server.identity(net).unwrap().asset_id, asset);
        assert_eq!(run(&mut l, a, &format!("destroytoy {net}")), (true, format!("Toy {net} successfully removed.")));
        assert!(l.server.identity(net).is_none());
    }
    assert!(l.world.toys.live.is_empty());
    l.world.sessions.get_mut(&a).unwrap().permissions = 0;
    assert!(run(&mut l, a, "spawntoy").1.contains("FacilityManagement"));
}

#[tokio::test]
async fn primitives_carry_their_arguments_and_collide() {
    let (mut l, a) = admin(1).await;
    let net = spawn(&mut l, a, "PrimitiveObject cube #F00 2 collidable");
    let data = payload(&mut l, net, true);
    // Position, rotation, scale, smoothing, static, then the primitive block
    // and the parent.
    assert_eq!(data.len(), 12 + 16 + 12 + 2 + 4 + 16 + 1 + 4);
    let mut r = NetworkReader::new(&data[28..]);
    assert_eq!(r.read_vector3().unwrap(), [2.; 3]);
    assert_eq!(r.read_u16().unwrap(), 0);
    assert_eq!(r.read_i32().unwrap(), CUBE);
    assert_eq!([(); 4].map(|_| r.read_f32().unwrap()), [1., 0., 0., 1.]);
    assert_eq!(r.read_u8().unwrap(), 1);
    let center = l.world.toys.live[&net].pose.translation.vector;
    let above = center + Vector::y() * 3.;
    let hit = |l: &Lobby| l.world.layout.scene.raycast_hit(above.into(), Vector::y() * -3., MOVEMENT).map(|h| h.collider);
    let handle = l.world.toys.live[&net].handles[0];
    assert_eq!(hit(&l), Some(handle));
    run(&mut l, a, &format!("destroytoy {net}"));
    assert_ne!(hit(&l), Some(handle));
    let ghost = spawn(&mut l, a, "primitiveobject 0 nocolor x visible");
    assert!(l.world.toys.live[&ghost].handles.is_empty());
    let Kind::Primitive { color, shape: 0, flags: 2 } = l.world.get::<Toy>(ghost, 0).unwrap().kind else { panic!() };
    assert_eq!(color, [0.5, 0.5, 0.5, 1.]);
    for (shape, name) in PRIMITIVES.iter().enumerate() {
        assert!(primitive_shape(shape as i32, [1.; 3]).is_some(), "{name}");
    }
    assert_eq!(html_color("#12345678").unwrap()[3], f32::from(0x78u8) / 255.);
    assert!(html_color("facade").is_none() && html_color("RED").is_some());
}

#[tokio::test]
async fn no_scale_of_a_toy_ends_the_process() {
    let (mut l, a) = admin(1).await;
    l.world.spawn_host(&mut l.server);
    let sizes = [0., -0., 1e-40, 1e-7, -1., 25., 1e10, -1e30, f32::MAX, f32::INFINITY, f32::NAN];
    let frame = |l: &mut Lobby| {
        l.server.begin_frame();
        l.world.update(&mut l.server, 1. / 60.);
        l.server.late_update(&mut l.world);
    };
    for (i, size) in sizes.into_iter().enumerate() {
        for shape in 0..PRIMITIVES.len() as i32 {
            for scale in [[size; 3], [size, 1., 1.], [1., size, sizes[(i + 1) % sizes.len()]]] {
                let net = l.world.spawn_primitive(&mut l.server, a, shape, [1.; 4], u8::MAX, scale).unwrap();
                l.world.layout.scene.raycast_hit(Default::default(), Vector::y(), MOVEMENT);
                run(&mut l, a, &format!("destroytoy {net}"));
            }
        }
        for asset in ORDER {
            spawn(&mut l, a, &format!("{} {size} {size} {size} {size}", command_name(asset)));
        }
        for kind in ["Box", "Sphere", "Capsule"] {
            spawn(&mut l, a, &format!("interactable {kind} {size} {size}"));
        }
        frame(&mut l);
    }
    frame(&mut l);
}

#[tokio::test]
async fn camera_toys_extend_the_079_cameras() {
    let (mut l, a) = admin(1).await;
    let mut last = 1;
    while l.world.layout.camera(last + 1).is_some() || l.world.layout.camera(last + 2).is_some() {
        last += 1;
    }
    let net = spawn(&mut l, a, "camerahcz");
    let Kind::Camera { id, ref label, constraints, .. } = l.world.get::<Toy>(net, 0).unwrap().kind else { panic!() };
    assert_eq!((label.as_str(), constraints), ("HczCameraToy", [[-21., 60.], [-100., 100.], [0., 2.]]));
    assert!(id > last);
    let camera = l.world.layout.camera(id).unwrap();
    assert_eq!(camera.position, l.server.identity(net).unwrap().position);
    assert_eq!(payload(&mut l, net, true).last_chunk(), Some(&id.to_le_bytes()));
    run(&mut l, a, &format!("destroytoy {net}"));
    assert!(l.world.layout.camera(id).is_none());
    let net = spawn(&mut l, a, "cameraez");
    let Kind::Camera { id: next, .. } = l.world.get::<Toy>(net, 0).unwrap().kind else { panic!() };
    assert_eq!(next, id + 1);
}

#[tokio::test]
async fn waypoint_toys_anchor_relative_positions() {
    let (mut l, a) = admin(1).await;
    let at = l.server.identity(a).unwrap().position;
    l.world.aim_motor(a, 90.);
    let before = l.world.layout.relative(at, 30.).unwrap();
    assert!(before.waypoint >= 32);
    // Too small to hold the player's feet.
    let small = spawn(&mut l, a, "waypoint 0.1 0.1 0.1 5");
    assert_eq!(l.world.layout.relative(at, 30.).unwrap().waypoint, before.waypoint);
    let net = spawn(&mut l, a, "waypoint 9 -9 999 50 true");
    let Kind::Waypoint { visualize: true, priority: 50., bounds, id } = l.world.get::<Toy>(net, 0).unwrap().kind else {
        panic!()
    };
    assert_eq!(bounds, [9., 9., MAX_BOUNDS]);
    assert!(id < 32);
    let point = l.world.layout.relative(at, 30.).unwrap();
    assert_eq!(point.waypoint, id);
    let back = l.world.layout.absolute(id, point.relative).unwrap();
    assert!((Vector::from(back) - Vector::from(at)).norm() < 1e-4);
    assert!((l.world.layout.world_yaw(id, point.yaw).rem_euclid(360.) - 30.).abs() < 1e-2);
    // Turned by 90 degrees, one meter ahead of the toy is its local z.
    let forward = l.world.layout.absolute(id, [0., 0., 1.]).unwrap();
    let origin = l.world.layout.absolute(id, [0.; 3]).unwrap();
    assert!((forward[0] - origin[0] - 1.).abs() < 0.01);
    for toy in [net, small] {
        run(&mut l, a, &format!("destroytoy {toy}"));
    }
    assert_eq!(l.world.layout.relative(at, 30.).unwrap().waypoint, before.waypoint);
}

#[tokio::test]
async fn targets_report_their_damage_and_buttons() {
    let (mut l, a) = admin(2).await;
    let b = l.players[1];
    let net = spawn(&mut l, a, "targetsport");
    l.drain();
    let center = l.world.target_center(net).unwrap();
    let pose = l.world.toys.live[&net].pose;
    let side = pose.rotation * Vector::x();
    let touch = l.world.layout.scene.raycast_hit((center + side).into(), side * -2., HITREG).unwrap();
    assert_eq!(l.world.target_of(touch.collider), Some(net));
    assert_eq!(l.world.targets_in_sphere(center + side, 1.1), [net]);
    assert!(l.world.targets_in_sphere(center + side * 3., 1.).is_empty());

    let handler = DamageHandler::new(Cause::Marshmallow, 25., l.world.footprint(a));
    assert!(l.world.damage_target(&mut l.server, net, &handler, center));
    let data = rpcs(&mut l, a, RECEIVE_DATA);
    let mut r = NetworkReader::new(&data[0]);
    assert_eq!(r.read_f32().unwrap(), 25.);
    let distance = (Vector::from(l.server.identity(a).unwrap().position) - center).norm();
    assert_eq!(r.read_f32().unwrap(), distance);
    assert!(rpcs(&mut l, b, RECEIVE_DATA).is_empty());
    assert!(!l.world.damage_target(&mut l.server, net, &DamageHandler::warhead(), center));

    // Buttons only answer admins in reach, and work in sync mode.
    let button = pose * Point::from(data_button(net, &l, 6));
    l.server.identity_mut(a).unwrap().position = button.coords.into();
    let press = |l: &mut Lobby, id, button| assert!(l.world.interact_toy(&mut l.server, id, net, button));
    press(&mut l, b, 6);
    press(&mut l, a, 0);
    assert!(rpcs(&mut l, a, SEND_INFO).is_empty());
    press(&mut l, a, 6);
    assert_eq!(l.world.get::<Toy>(net, 0).unwrap().kind, Kind::Target { sync: true });
    let delta = payload(&mut l, net, false);
    assert_eq!(delta, [&0u64.to_le_bytes()[..], &32u64.to_le_bytes(), &32u64.to_le_bytes(), &[1]].concat());
    press(&mut l, a, 0);
    press(&mut l, a, 2);
    let info = rpcs(&mut l, b, SEND_INFO);
    assert_eq!(info.last().unwrap()[..], [20u32.to_le_bytes(), 1u32.to_le_bytes()].concat());
    l.drain();
    assert!(l.world.damage_target(&mut l.server, net, &handler, center));
    assert_eq!(rpcs(&mut l, b, RECEIVE_DATA).len(), 1);
    press(&mut l, a, 5);
    assert!(l.server.identity(net).is_none());
}
fn data_button(net: u32, l: &Lobby, button: u8) -> Vec3 {
    data().toys[&l.world.toys.live[&net].asset].buttons[&button]
}

#[tokio::test]
async fn interactables_answer_presses_or_searches() {
    let (mut l, a) = admin(1).await;
    let console = |l: &mut Lobby| std::mem::take(&mut l.world.toys.events);
    let instant = spawn(&mut l, a, "interactable sphere");
    assert!(l.world.interact_toy(&mut l.server, a, instant, 0));
    let events = console(&mut l);
    assert!(events[0].ends_with(") triggered OnInteraction"), "{events:?}");
    assert!(events[0].starts_with("ReferenceHub (Name='"));
    // The collider does not block movement or sight.
    let handle = l.world.toys.live[&instant].handles[0];
    assert!(!l.world.layout.scene.flagged(handle, MOVEMENT | ATTACK | SCP_VISION));

    let slow = spawn(&mut l, a, "interactable box 2 0.5");
    assert!(l.world.interact_toy(&mut l.server, a, slow, 0));
    assert!(console(&mut l).is_empty());
    let now = l.server.local_time();
    let body = Session { target: slow, initial: now, finish: now + 2. };
    l.world.receive_search(&mut l.server, a, Request { id: 1, body });
    assert!(console(&mut l)[0].ends_with("OnSearching"));
    l.world.update_searches(&mut l.server, &[a]);
    assert!(console(&mut l).is_empty());
    l.world.abort_search(&mut l.server, a, 1);
    assert!(console(&mut l)[0].ends_with("OnSearchAborted"));
    let body = Session { target: instant, initial: now, finish: now };
    l.world.receive_search(&mut l.server, a, Request { id: 2, body });
    assert!(console(&mut l).is_empty());
}

#[tokio::test]
async fn visualized_colliders_toggle_by_room() {
    let (mut l, a) = admin(1).await;
    l.world.layout.build_scene();
    let (ok, text) = run(&mut l, a, "viscols");
    assert!(ok, "{text}");
    let count: usize = text.split(' ').nth(2).unwrap().parse().unwrap();
    assert!(count > 0);
    assert_eq!(l.world.toys.live.len(), count);
    assert!(l.world.toys.live.values().all(|t| t.handles.is_empty()));
    assert_eq!(run(&mut l, a, "visualizecolliders").1, "Colliders visualization turned off.");
    assert!(l.world.toys.live.is_empty() && l.world.toys.visualized.is_empty());
    l.set_role(a, Role::Spectator);
    assert_eq!(run(&mut l, a, "viscols").1, "You need to be alive to run this command!");
}
