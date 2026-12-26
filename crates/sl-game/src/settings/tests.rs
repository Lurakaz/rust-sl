use super::*;
use crate::{round::CommandSender, test_support::Lobby};
use sl_core::EntityStore;
use sl_mirror::NetworkReader;

async fn admin(count: usize) -> (Lobby, u32) {
    let mut l = Lobby::new(count, Default::default()).await;
    let a = l.players[0];
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << FACILITY_MANAGEMENT | 1 << PERMISSIONS_MANAGEMENT;
    l.set_role(a, Role::ClassD);
    (l, a)
}
fn run(l: &mut Lobby, id: u32, args: &[&str]) -> (bool, String) {
    l.world.player_command(&mut l.server, CommandSender::Player(id), "sssexample", args).unwrap()
}
fn respond(l: &mut Lobby, id: u32, code: u8, setting: i32, payload: &[u8]) {
    l.world.setting_received(&mut l.server, id, code, setting, payload).unwrap();
}
type Pack = (i32, u8, Option<(u8, i32)>);
/// Version, count, and the type and id of the first setting.
fn packs(l: &mut Lobby, id: u32) -> Vec<Pack> {
    let raw = l.outgoing(id, ENTRIES_PACK);
    raw.iter()
        .map(|m| {
            let mut r = NetworkReader::new(&m[2..]);
            let (version, count) = (r.read_i32().unwrap(), r.read_u8().unwrap());
            (version, count, (count > 0).then(|| (r.read_u8().unwrap(), r.read_i32().unwrap())))
        })
        .collect()
}
/// The labels of the SSSUpdateMessages.
fn labels(l: &mut Lobby, id: u32) -> Vec<String> {
    let raw = l.outgoing(id, UPDATE);
    raw.iter()
        .map(|m| {
            let mut r = NetworkReader::new(&m[2..]);
            r.read_i32().unwrap();
            assert_eq!(r.read_u8().unwrap(), 7);
            let length = r.read_i32().unwrap() as usize;
            assert_eq!(length, m.len() - 11);
            assert!(r.read_bool().unwrap());
            r.read_string().unwrap().unwrap().to_owned()
        })
        .collect()
}

#[tokio::test]
async fn joining_sends_the_definitions_and_the_command_switches_examples() {
    let (mut l, a) = admin(1).await;
    assert_eq!(packs(&mut l, a), [(1, 0, None)]);
    let (ok, list) = run(&mut l, a, &[]);
    assert!(ok && list.contains("\n - ('4') - Primitive Spawner\n - ('5') - Light Spawner\n\nUse 'stop'"), "{list}");
    assert_eq!(run(&mut l, a, &["stop"]), (false, "No example implementation active.".into()));
    assert_eq!(run(&mut l, a, &["6"]).1, "Index 6 out of range.");
    assert!(run(&mut l, a, &["x"]).1.starts_with("Invalid argument."));
    for (i, (example, name)) in EXAMPLES.iter().enumerate() {
        assert_eq!(run(&mut l, a, &[&i.to_string()]), (true, format!("{name} activated.")));
        let count = [26, 4, 11, 16, 12, 13][i];
        assert_eq!(packs(&mut l, a).last().unwrap().1, count, "{example:?}");
        assert!(run(&mut l, a, &[&i.to_string()]).1.starts_with("This example"));
        assert!(run(&mut l, a, &[&((i + 1) % 6).to_string()]).1.starts_with("Another example"));
        assert_eq!(run(&mut l, a, &["STOP"]), (true, format!("{name} successfully deactivated.")));
        assert_eq!(packs(&mut l, a), [(1, 0, None)]);
    }
    l.world.sessions.get_mut(&a).unwrap().permissions = 0;
    assert_eq!(run(&mut l, a, &[]).1, "You are not authorized to run this command");
}

#[test]
fn entries_follow_the_serialize_entry_overrides() {
    let mut w = NetworkWriter::new();
    spawner(Spawnable::Light)[1].write(&mut w);
    let mut r = NetworkReader::new(w.as_slice());
    assert_eq!((r.read_u8().unwrap(), r.read_i32().unwrap()), (4, 0));
    assert_eq!(r.read_string().unwrap(), Some("Intensity"));
    assert_eq!(r.read_string().unwrap(), None);
    assert_eq!((r.read_u8().unwrap(), r.read_bool().unwrap()), (255, true));
    assert_eq!([0; 3].map(|_| r.read_f32().unwrap()), [1., 0., 100.]);
    assert!(!r.read_bool().unwrap());
    assert_eq!(r.read_string().unwrap(), Some("0.00"));
    assert_eq!(r.read_string().unwrap(), Some("x{0}"));
    assert_eq!(r.remaining(), 0);
    assert_eq!(single_text(12.345_678), "12.34568");
    assert_eq!(single_text(1234.5), "1234.5");
}

#[tokio::test]
async fn abilities_boost_humans_and_drain_them_while_moving() {
    let (mut l, a) = admin(1).await;
    run(&mut l, a, &["1"]);
    respond(&mut l, a, 1, SPEED_BOOST_KEY, &[1]);
    assert_eq!(l.world.effect(a, MOVEMENT_BOOST), 60);
    let health = l.world.stats(a).unwrap().cur(crate::stats::StatId::Health);
    l.world.update_setting_abilities(&mut l.server, 1.);
    assert_eq!(l.world.stats(a).unwrap().cur(crate::stats::StatId::Health), health);
    l.world.set_motor_velocity(a, [3., 0., 0.]);
    l.world.update_setting_abilities(&mut l.server, 1.);
    assert_eq!(l.world.stats(a).unwrap().cur(crate::stats::StatId::Health), health - 5.);
    respond(&mut l, a, 1, SPEED_BOOST_KEY, &[0]);
    assert_eq!(l.world.effect(a, MOVEMENT_BOOST), 0);
    // In toggle mode only the presses count.
    respond(&mut l, a, 3, SPEED_BOOST_TOGGLE, &[1]);
    respond(&mut l, a, 1, SPEED_BOOST_KEY, &[1]);
    respond(&mut l, a, 1, SPEED_BOOST_KEY, &[0]);
    assert_eq!(l.world.effect(a, MOVEMENT_BOOST), 60);
    l.set_role(a, Role::Scp173);
    assert!(l.world.specific.boosts.is_empty());
    respond(&mut l, a, 1, SPEED_BOOST_KEY, &[1]);
    assert_eq!(l.world.effect(a, MOVEMENT_BOOST), 0);
}

#[tokio::test]
async fn a_medkit_heals_the_ally_in_front() {
    let (mut l, a) = admin(2).await;
    let b = l.players[1];
    l.set_role(b, Role::ClassD);
    run(&mut l, a, &["1"]);
    let forward = rapier3d::prelude::Vector::z();
    let far = rapier3d::prelude::Vector::new(500., 500., 500.);
    l.look_along(a, far, forward);
    let feet: [f32; 3] = l.server.identity(a).unwrap().position;
    l.server.identity_mut(b).unwrap().position = [feet[0], feet[1], feet[2] + 2.];
    l.world.stats_mut(b).set(crate::stats::StatId::Health, 10., 0.);
    let health = |l: &Lobby| l.world.stats(b).unwrap().cur(crate::stats::StatId::Health);
    respond(&mut l, a, 1, HEAL_ALLY, &[1]);
    assert_eq!(health(&l), 10.);
    let serial = l.world.server_add_item(&mut l.server, a, ItemType::Medkit).unwrap();
    l.world.server_select_item(&mut l.server, a, serial);
    respond(&mut l, a, 1, HEAL_ALLY, &[1]);
    assert_eq!(health(&l), 60.);
    assert!(l.world.inventory(a).unwrap().items.get(serial).is_none());
}

#[tokio::test]
async fn pages_and_the_scanner_answer_only_the_sender() {
    let (mut l, a) = admin(2).await;
    let b = l.players[1];
    l.set_role(b, Role::Scientist);
    run(&mut l, a, &["3"]);
    let page = stable_hash(PAGE_SELECTOR);
    l.drain();
    respond(&mut l, a, 2, page, &[2]);
    assert_eq!(packs(&mut l, a), [(1, 9, Some((2, page)))]);
    respond(&mut l, a, 2, page, &[9]);
    assert!(packs(&mut l, a).is_empty() && packs(&mut l, b).is_empty());
    run(&mut l, a, &["stop"]);
    run(&mut l, a, &["2"]);
    let at = l.server.identity(a).unwrap().position;
    l.server.identity_mut(b).unwrap().position = [at[0], at[1], at[2] + 2.5];
    respond(&mut l, a, 6, stable_hash(SCAN_BUTTON), &[]);
    let text = labels(&mut l, a).remove(0);
    assert!(text.starts_with("Detected humans: \n-") && text.ends_with("(<color=#FFFF7CFF>Scientist</color>) - 2.5 m"), "{text}");
    assert!(labels(&mut l, b).is_empty());
    l.set_role(a, Role::Spectator);
    respond(&mut l, a, 6, stable_hash(SCAN_BUTTON), &[]);
    assert_eq!(labels(&mut l, a), ["Your current role is not supported."]);
}

#[tokio::test]
async fn spawners_create_and_destroy_configured_toys() {
    let (mut l, a) = admin(2).await;
    let b = l.players[1];
    l.drain();
    run(&mut l, a, &["4"]);
    // Only administrators get the settings, everybody the color text.
    assert!(packs(&mut l, b).is_empty());
    respond(&mut l, a, 5, 4, &[8, 0, b'2', b'5', b'5', b' ', b'0', b' ', b'x']);
    respond(&mut l, a, 4, 5, &[0, 0, 0x48, 0x42, 0]);
    assert_eq!(labels(&mut l, a).last().unwrap(), "Selected color: <color=#FF00FF80>███████████</color>");
    respond(&mut l, a, 2, 2, &[3]);
    respond(&mut l, a, 3, 6, &[1]);
    for id in [9, 10, 11] {
        respond(&mut l, a, 4, id, &[0, 0, 0, 0x40, 0]);
    }
    respond(&mut l, b, 6, 0, &[]);
    assert_eq!(l.world.specific.defined.len(), 12);
    respond(&mut l, a, 6, 0, &[]);
    respond(&mut l, a, 6, 0, &[]);
    let defined = &l.world.specific.defined;
    assert_eq!(defined.len(), 16);
    assert_eq!(defined[13].label, "All Primitives");
    let (first, second) = (defined[14].id, defined[15].id);
    let hint = defined[14].hint.clone().unwrap();
    assert!(hint.starts_with("Cube Color: RGBA(1.000, 0.000, 1.000, 0.500) Size: (2.00, 2.00, 2.00) SpawnPosition: ("), "{hint}");
    assert!(hint.ends_with(" at round time 00:00:00.000"), "{hint}");
    assert_eq!(l.server.identity(first as u32).unwrap().scale, [2.; 3]);
    assert!(l.world.serialize(first as u32, 0, &mut NetworkWriter::new(), true).is_ok());
    respond(&mut l, a, 6, first, &[]);
    assert!(l.server.identity(first as u32).is_none());
    assert_eq!(l.world.specific.defined.len(), 15);
    respond(&mut l, a, 6, 1, &[]);
    assert!(l.server.identity(second as u32).is_none());
    assert_eq!(l.world.specific.defined.len(), 12);
    assert!(!l.world.specific.any_spawned);
    run(&mut l, a, &["stop"]);
    run(&mut l, a, &["5"]);
    // ReceivedUserSettings outlives the example: dropdown 2 still selects Red.
    respond(&mut l, a, 6, 11, &[]);
    let hint = l.world.specific.defined.last().unwrap().hint.clone().unwrap();
    assert!(hint.starts_with("Spot Color: RGBA(1.000, 0.000, 0.000, 1.000) SpawnPosition: ("), "{hint}");
}

#[tokio::test]
async fn plugins_make_the_menu_and_hear_the_answers() {
    use sl_plugin::api::settings;
    let (mut l, a) = admin(1).await;
    let spy = crate::plugins::tests::Spy::new(&mut l);
    l.plugin(|| {
        settings::define(vec![
            Setting::header("Mine"),
            Setting::slider(5, "Volume", 0., 10., 3.),
            Setting::input(6, "Name", 4),
            Setting::button(7, "Dance", "Go"),
        ])
    });
    assert_eq!(packs(&mut l, a).last().unwrap().1, 4);
    let mut slider = 7.5f32.to_le_bytes().to_vec();
    slider.push(1);
    respond(&mut l, a, 4, 5, &slider);
    let mut text = sl_mirror::NetworkWriter::new();
    text.write_string(Some("abcdef")).unwrap();
    respond(&mut l, a, 5, 6, text.as_slice());
    respond(&mut l, a, 6, 7, &[]);
    respond(&mut l, a, 6, 8, &[]);
    let answers: Vec<_> = spy.took::<PlayerChangedSetting>().into_iter().map(|e| (e.player, e.id, e.answer)).collect();
    let expected = [
        (5, SettingAnswer::Slider(7.5, true)),
        (6, SettingAnswer::Input("abcd".into())),
        (7, SettingAnswer::Pressed),
    ];
    assert_eq!(answers, expected.map(|(id, answer)| (Player(a), id, answer)));
}
