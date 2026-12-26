//! What plugins change in events reaches the game.
use super::*;
use api_types::*;

async fn duel(a: Role, b: Role) -> (Lobby, Spy, Player, Player) {
    let mut l = lobby(2).await;
    let spy = Spy::new(&mut l);
    l.world.force_round_start(&mut l.server);
    l.set_role(l.players[0], a);
    l.set_role(l.players[1], b);
    spy.names();
    let (a, b) = (Player(l.players[0]), Player(l.players[1]));
    (l, spy, a, b)
}
fn frame(l: &mut Lobby) {
    crate::Game::update(&mut l.world, &mut l.server, 0.05);
    l.server.begin_frame();
    l.drain();
}

/// Events nobody shows would only confuse the authors of plugins.
#[test]
fn the_game_shows_every_event() {
    fn read(folder: &std::path::Path, text: &mut String) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read(&path, text);
            } else if !path.ends_with("tests.rs") && !path.to_string_lossy().contains("tests") {
                *text += &std::fs::read_to_string(&path).unwrap();
            }
        }
    }
    let mut text = String::new();
    read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut text);
    let shown = |name: &str| [" ", "::"].iter().any(|before| text.contains(&format!("{before}{name} {{")));
    let missing: Vec<_> = EVENTS.iter().map(|e| e.1).filter(|name| !shown(name)).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[tokio::test]
async fn damage_can_be_changed_and_death_refused() {
    let (mut l, spy, a, b) = duel(Role::NtfCaptain, Role::ClassD).await;
    let health = |l: &mut Lobby| l.plugin(|| b.health());
    spy.on(|e: &mut PlayerHurting| e.damage.amount *= 2.);
    l.plugin(|| b.damage(10., "Test"));
    assert_eq!(health(&mut l), 80.);
    let hurt = spy.took::<PlayerHurt>();
    assert_eq!((hurt[0].player, hurt[0].damage.amount), (b, 20.));

    spy.on(|e: &mut PlayerHurting| e.cancel());
    l.plugin(|| b.damage(10., "Test"));
    assert_eq!(health(&mut l), 80.);
    assert!(spy.took::<PlayerHurt>().is_empty());

    spy.on(|_: &mut PlayerHurting| {});
    spy.on(|e: &mut PlayerDying| e.cancel());
    l.plugin(|| b.damage_by(a, 500.));
    assert_eq!((health(&mut l), l.plugin(|| b.role())), (1., Role::ClassD));
    assert_eq!(spy.took::<PlayerDying>()[0].attacker, Some(a));
    spy.on(|_: &mut PlayerDying| {});
    l.plugin(|| b.damage_by(a, 500.));
    assert_eq!(l.plugin(|| b.role()), Role::Spectator);
    let died = spy.took::<PlayerDied>();
    assert_eq!((died[0].player, died[0].attacker, died[0].old), (b, Some(a), Role::ClassD));
}

#[tokio::test]
async fn roles_loadouts_and_spawn_points_can_be_changed() {
    let (mut l, spy, a, _) = duel(Role::Spectator, Role::ClassD).await;
    spy.on(|e: &mut PlayerChangingRole| {
        if e.role == Role::ClassD {
            e.role = Role::Scientist;
        }
    });
    spy.on(|e: &mut PlayerReceivingLoadout| {
        e.items = vec![ItemType::Coin, ItemType::Medkit];
        e.ammo = vec![(ItemType::Ammo9x19, 7)];
    });
    let spot = l.plugin(|| map::door("GATE_B").unwrap().position()) + Vec3::new(0., 2., 3.);
    spy.on(move |e: &mut PlayerSpawning| e.position = spot);
    l.plugin(|| a.spawn_as(Role::ClassD));
    l.plugin(|| {
        assert_eq!(a.role(), Role::Scientist);
        let kinds: Vec<_> = a.items().iter().map(|i| i.kind()).collect();
        assert_eq!(kinds, [ItemType::Coin, ItemType::Medkit]);
        assert_eq!(a.ammo(ItemType::Ammo9x19), 7);
        assert!(a.distance_to(spot) < 0.1, "{:?}", a.position());
    });
    assert_eq!(spy.took::<PlayerChangedRole>()[0].role, Role::Scientist);

    spy.on(|e: &mut PlayerChangingRole| e.cancel());
    l.plugin(|| a.spawn_as(Role::Tutorial));
    assert_eq!(l.plugin(|| a.role()), Role::Scientist);
    assert!(spy.took::<PlayerChangedRole>().is_empty());
}

#[tokio::test]
async fn effects_are_seen_once_and_can_be_changed_or_refused() {
    let (mut l, spy, a, _) = duel(Role::ClassD, Role::ClassD).await;
    frame(&mut l);
    frame(&mut l);
    spy.names();
    l.plugin(|| a.enable_effect(Effect::Burned, 1, 10.));
    frame(&mut l);
    let seen = spy.took::<PlayerUpdatedEffect>();
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].effect, seen[0].old, seen[0].intensity), (Effect::Burned, 0, 1));
    assert!((9. ..=10.).contains(&seen[0].seconds), "{}", seen[0].seconds);
    frame(&mut l);
    assert!(spy.took::<PlayerUpdatedEffect>().is_empty());

    spy.on(|e: &mut PlayerUpdatingEffect| {
        if e.effect == Effect::Exhausted {
            (e.intensity, e.seconds) = (3, 30.);
        } else {
            e.cancel();
        }
    });
    l.plugin(|| {
        a.enable_effect(Effect::Exhausted, 1, 5.);
        a.enable_effect(Effect::Deafened, 1, 5.);
        a.disable_effect(Effect::Burned);
    });
    frame(&mut l);
    let now = l.plugin(|| [Effect::Exhausted, Effect::Deafened, Effect::Burned].map(|e| a.effect(e)));
    assert_eq!(now, [3, 0, 1]);
    assert!(l.plugin(|| a.effect_time_left(Effect::Exhausted)) > 25.);
}

#[tokio::test]
async fn moving_around_is_noticed() {
    let (mut l, spy, a, b) = duel(Role::ClassD, Role::Spectator).await;
    frame(&mut l);
    frame(&mut l);
    spy.names();
    let gate = l.plugin(|| map::door("GATE_B").unwrap());
    let start = l.plugin(|| a.room());
    l.plugin(|| a.teleport(gate.position() + Vec3::new(0., 1.5, 0.)));
    frame(&mut l);
    let moved = spy.took::<PlayerChangedRoom>();
    assert_eq!((moved[0].player, moved[0].old), (a, start));
    assert_eq!(moved[0].room, l.plugin(|| a.room()));
    assert_eq!(spy.took::<PlayerChangedZone>()[0].zone, l.plugin(|| a.zone()));
    l.plugin(|| a.jump(5.));
    frame(&mut l);
    assert!(spy.took::<PlayerJumped>()[0].strength > 4.);
    frame(&mut l);
    assert!(spy.took::<PlayerJumped>().is_empty());

    l.world.deaths.spectating.insert(b.0, a.0);
    l.plugin(|| gate.lock(DoorLock::ADMIN));
    frame(&mut l);
    let watched = spy.took::<PlayerChangedSpectator>();
    assert_eq!((watched[0].player, watched[0].target), (b, Some(a)));
    let locked = spy.took::<DoorLockChanged>();
    assert_eq!((locked[0].door, locked[0].locks), (gate, DoorLock::ADMIN));
    let room = l.plugin(|| a.room().unwrap());
    l.plugin(|| {
        room.black_out(1.);
        room.set_light_color(Some(Color::RED));
    });
    frame(&mut l);
    let lights = spy.took::<RoomLightsChanged>();
    assert!(lights.iter().any(|e| (e.room, e.on) == (room, false)), "{lights:?}");
    let colors = spy.took::<RoomColorChanged>();
    assert!(colors.iter().any(|e| (e.room, e.color) == (room, Some(Color::RED))), "{colors:?}");
}

#[tokio::test]
async fn computers_level_up_and_change_cameras_as_plugins_like() {
    let (mut l, spy, a, _) = duel(Role::Scp079, Role::ClassD).await;
    spy.on(|e: &mut Scp079GainingExperience| e.amount *= 3);
    let gain = |l: &mut Lobby| l.world.experience_command(&mut l.server, a.0, "addexperience", 30);
    gain(&mut l);
    assert_eq!(l.plugin(|| (scp079::experience(a), scp079::level(a))), (90, 1));
    assert_eq!(spy.took::<Scp079GainedExperience>()[0].amount, 90);
    spy.on(|e: &mut Scp079LevelingUp| e.cancel());
    gain(&mut l);
    assert_eq!(l.plugin(|| (scp079::experience(a), scp079::level(a))), (99, 1));
    assert_eq!(spy.took::<Scp079LevelingUp>()[0].tier, 2);
    assert!(spy.took::<Scp079LeveledUp>().is_empty());
    spy.on(|_: &mut Scp079LevelingUp| {});
    l.plugin(|| scp079::set_level(a, 5));
    assert_eq!(l.plugin(|| (scp079::level(a), scp079::max_energy(a))), (5, 200.));
    assert_eq!(spy.took::<Scp079LeveledUp>()[0].tier, 5);

    let cameras = l.plugin(map::cameras);
    l.plugin(|| {
        scp079::set_energy(a, 1000.);
        scp079::set_camera(a, cameras[3]);
    });
    l.plugin(|| assert_eq!((scp079::camera(a), scp079::energy(a)), (Some(cameras[3]), 200.)));
    let press = |l: &mut Lobby, camera: Camera| {
        let mut payload = vec![0];
        payload.extend((camera.0 as u16).to_le_bytes());
        l.world.computer_input(&mut l.server, a.0, "Scp079CurrentCameraSync", &mut sl_mirror::NetworkReader::new(&payload));
        l.plugin(|| scp079::camera(a).unwrap())
    };
    spy.on(|e: &mut Scp079ChangingCamera| e.cancel());
    assert_eq!(press(&mut l, cameras[4]), cameras[3]);
    assert!(spy.took::<Scp079ChangedCamera>().is_empty());
    let other = cameras[5];
    spy.on(move |e: &mut Scp079ChangingCamera| e.camera = other);
    assert_eq!(press(&mut l, cameras[4]), other);
    assert_eq!(spy.took::<Scp079ChangedCamera>()[0].camera, other);

    l.plugin(|| scp079::cut_signal(a, 3.));
    assert!(!l.plugin(|| scp079::has_signal(a)));
    l.plugin(|| scp079::cut_signal(a, 0.));
    assert!(l.plugin(|| scp079::has_signal(a)));
}
