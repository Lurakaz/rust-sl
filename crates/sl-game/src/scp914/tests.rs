use super::*;
use crate::{state::Scp914Controller, test_support::Lobby};

async fn lobby(mode: i32) -> (Lobby, u32) {
    let mut cfg = sl_config::GameConfig::from_yaml(&Default::default(), &Default::default(), 0);
    cfg.scp914_mode = mode;
    let mut l = Lobby::new(1, cfg).await;
    let a = l.players[0];
    l.world.generate_layout(&mut l.server, 1);
    l.set_role(a, RoleTypeId::ClassD);
    let serials: Vec<u16> = l.world.inventory(a).unwrap().items.iter().map(|i| i.0).collect();
    for serial in serials {
        l.world.server_remove_item(&mut l.server, a, serial);
    }
    l.drain();
    (l, a)
}

fn at_intake(l: &mut Lobby, id: u32) {
    let intake = l.world.scp914.as_ref().unwrap().intake;
    assert!(l.world.override_position(&mut l.server, id, intake.into()));
}

fn spawn(l: &mut Lobby, kind: ItemType) -> u32 {
    let intake = l.world.scp914.as_ref().unwrap().intake;
    l.world.scp914_spawn(&mut l.server, kind, intake, [0., 0., 0., 1.]).unwrap()
}

/// (kind, distance to the output chamber) of every loose pickup near either chamber.
fn near(l: &Lobby, output: bool) -> Vec<ItemType> {
    let c = l.world.scp914.as_ref().unwrap();
    let center = if output { c.output } else { c.intake };
    let mut found: Vec<_> = l
        .world
        .inventory
        .pickups
        .bodies
        .iter()
        .filter(|(_, b)| (b.position - center).norm() < 0.5)
        .map(|(&net, _)| l.world.pickup(net).unwrap().info.kind)
        .collect();
    found.sort_by_key(|&k| k as i32);
    found
}

fn upgrade(l: &mut Lobby, setting: u8) {
    let (net, component) = l.world.scp914.as_ref().map(|c| (c.net, c.component)).unwrap();
    l.world.edit::<Scp914Controller>(net, component, 1).knob = setting;
    l.world.scp914_upgrade(&mut l.server);
}

#[test]
fn ammo_exchange_keeps_the_change() {
    use ItemType::*;
    let price = |k| processor(k).unwrap().price.unwrap();
    assert_eq!((price(Ammo556x45), price(Ammo12gauge)), (3, 5));
    // 5 x 3 = 3 x 5; the two spare rounds are returned.
    assert_eq!(exchange_ammo(Ammo556x45, Ammo12gauge, 12), (6, 2));
    assert_eq!(exchange_ammo(Ammo556x45, Ammo556x45, 4), (4, 0));
    assert_eq!(exchange_ammo(Ammo556x45, Coin, 4), (0, 4));
    assert_eq!(function_hash(PLAY_SOUND), 1143347406u32 as u16);
}

#[test]
fn every_recipe_targets_a_known_item() {
    for kind in (0..80).filter_map(ItemType::from_i32) {
        let Some(p) = processor(kind) else { continue };
        let all: Vec<i32> = match &p.outputs {
            Some(Outputs::Items(o)) => o.iter().flatten().copied().collect(),
            Some(Outputs::Firearms(o)) => o.iter().flatten().flat_map(|o| o.items.clone()).collect(),
            None => p.ammo.into_iter().flatten().collect(),
        };
        for id in all {
            assert!(id == -1 || ItemType::from_i32(id).is_some_and(|k| template(k).is_some()), "{kind:?} -> {id}");
        }
    }
}

#[tokio::test]
async fn knob_and_sequence_drive_the_doors_and_the_upgrade() {
    let (mut l, a) = lobby(7).await;
    let c = l.world.scp914.as_ref().unwrap();
    let (net, component, point) = (c.net, c.component, c.points.iter().rev().find(|p| p.0 == CHANGE_MODE).unwrap().1);
    let doors = c.doors.map(|k| l.world.doors.find_object(&k).unwrap());
    let knob = |l: &Lobby| l.world.get::<Scp914Controller>(net, component).unwrap().knob;
    // Too far away.
    assert!(l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE));
    assert_eq!(knob(&l), ROUGH);
    l.server.identity_mut(a).unwrap().position = point;
    l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE);
    l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE);
    assert_eq!(knob(&l), COARSE, "the second turn is on cooldown");
    for expected in [ONE_TO_ONE, FINE, VERY_FINE, ROUGH, COARSE] {
        l.world.update_scp914(&mut l.server, 0.2);
        l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE);
        assert_eq!(knob(&l), expected);
    }
    l.world.update_scp914(&mut l.server, 0.2);
    spawn(&mut l, ItemType::KeycardScientist);
    l.world.interact_scp914(&mut l.server, a, net, ACTIVATE);
    let open = |l: &Lobby| doors.map(|i| l.world.doors.list[i].vars.target);
    let run = |l: &mut Lobby, seconds: f32| {
        for _ in 0..(seconds * 20.).round() as usize {
            l.world.update_scp914(&mut l.server, 0.05);
        }
    };
    run(&mut l, 0.7);
    assert_eq!(open(&l), [true; 2]);
    run(&mut l, 0.3);
    assert_eq!(open(&l), [false; 2]);
    run(&mut l, 8.8);
    assert_eq!(near(&l, false), [ItemType::KeycardScientist]);
    run(&mut l, 0.4);
    assert_eq!(near(&l, false), []);
    assert_eq!(near(&l, true), [ItemType::KeycardJanitor]);
    l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE);
    assert_eq!(knob(&l), COARSE, "busy");
    run(&mut l, 3.6);
    assert_eq!(open(&l), [true; 2]);
    run(&mut l, 2.4);
    l.world.interact_scp914(&mut l.server, a, net, CHANGE_MODE);
    assert_eq!(knob(&l), ONE_TO_ONE);
}

#[tokio::test]
async fn players_move_and_only_the_held_item_is_upgraded() {
    let (mut l, a) = lobby(7).await;
    let held = l.world.server_add_item(&mut l.server, a, ItemType::KeycardScientist).unwrap();
    l.world.server_add_item(&mut l.server, a, ItemType::KeycardScientist).unwrap();
    l.world.server_select_item(&mut l.server, a, held);
    at_intake(&mut l, a);
    upgrade(&mut l, COARSE);
    let kinds: Vec<_> = l.world.inventory(a).unwrap().items.iter().map(|i| i.1.kind).collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&ItemType::KeycardJanitor) && kinds.contains(&ItemType::KeycardScientist));
    let output = l.world.scp914.as_ref().unwrap().output;
    let position = Vector::from(l.server.identity(a).unwrap().position);
    assert!((position - output).norm() < 0.05);
    // Standing at the output, the player is outside the intake.
    upgrade(&mut l, COARSE);
    assert_eq!(l.world.inventory(a).unwrap().items.len(), 2);
}

#[tokio::test]
async fn whole_inventory_mode_and_teleport_only_mode() {
    for (mode, kind) in [(3, ItemType::KeycardJanitor), (5, ItemType::KeycardScientist)] {
        let (mut l, a) = lobby(mode).await;
        for _ in 0..2 {
            l.world.server_add_item(&mut l.server, a, ItemType::KeycardScientist).unwrap();
        }
        at_intake(&mut l, a);
        upgrade(&mut l, COARSE);
        let inv = &l.world.inventory(a).unwrap().items;
        assert!(inv.len() == 2 && inv.iter().all(|i| i.1.kind == kind), "{mode}");
    }
}

#[tokio::test]
async fn special_processors_replace_or_recharge() {
    let (mut l, a) = lobby(7).await;
    for (kind, setting, expected) in [
        (ItemType::SCP1344, ONE_TO_ONE, vec![ItemType::Adrenaline, ItemType::GrenadeFlash]),
        (ItemType::SCP1344, VERY_FINE, vec![ItemType::Adrenaline, ItemType::Adrenaline, ItemType::SCP2176]),
        (ItemType::SCP2176, ONE_TO_ONE, vec![ItemType::Coin; COINS]),
        (ItemType::SCP2176, ROUGH, vec![]),
        (ItemType::ParticleDisruptor, ONE_TO_ONE, vec![ItemType::Jailbird]),
        (ItemType::ParticleDisruptor, FINE, vec![ItemType::ParticleDisruptor]),
        (ItemType::GunCOM15, FINE, vec![ItemType::GunCOM18]),
        (ItemType::GunCOM15, ONE_TO_ONE, vec![ItemType::GunCOM15]),
    ] {
        spawn(&mut l, kind);
        upgrade(&mut l, setting);
        let mut expected = expected;
        expected.sort_by_key(|&k| k as i32);
        assert_eq!(near(&l, true), expected, "{kind:?} {setting}");
        assert_eq!(near(&l, false), [], "{kind:?} {setting}");
        let left: Vec<u32> = l.world.inventory.pickups.bodies.keys().copied().collect();
        for net in left {
            l.world.destroy_pickup(&mut l.server, net);
        }
    }
    // JailbirdPickup.ServerOnUpgraded and the wear carried back to the owner.
    let serial = l.world.server_add_item(&mut l.server, a, ItemType::Jailbird).unwrap();
    l.world.server_select_item(&mut l.server, a, serial);
    at_intake(&mut l, a);
    upgrade(&mut l, COARSE);
    assert!(l.world.inventory(a).unwrap().items.get(serial).is_some());
    let net = l.world.server_drop_item(&mut l.server, a, serial).unwrap();
    assert_eq!(l.world.pickup(net).unwrap().extra, Extra::Jailbird(4));
}

#[tokio::test]
async fn the_micro_hid_breaks_recharges_and_repairs() {
    let (mut l, _) = lobby(7).await;
    let net = spawn(&mut l, ItemType::MicroHID);
    let serial = l.world.pickup(net).unwrap().info.serial;
    upgrade(&mut l, COARSE);
    assert!(l.world.micro_broken(serial));
    let intake = l.world.scp914.as_ref().unwrap().intake;
    l.world.move_pickup(&mut l.server, net, intake.into());
    upgrade(&mut l, FINE);
    assert!(l.world.micro_broken(serial));
    l.world.move_pickup(&mut l.server, net, intake.into());
    upgrade(&mut l, VERY_FINE);
    assert!(!l.world.micro_broken(serial));
    assert_eq!(l.world.pickup(net).unwrap().info.serial, serial);
}

#[tokio::test]
async fn firearms_return_their_ammo_and_ammo_is_exchanged() {
    let (mut l, a) = lobby(7).await;
    let serial = l
        .world
        .server_add_item_reason(&mut l.server, a, ItemType::GunCOM18, crate::inventory::AddReason::AdminCommand, 0)
        .unwrap();
    let (ammo, stored) = l.world.stored_ammo(serial, ItemType::GunCOM18).unwrap();
    assert!(ammo == ItemType::Ammo9x19 && stored > 0);
    let before = l.world.inventory(a).unwrap().cur_ammo(ammo);
    l.world.server_select_item(&mut l.server, a, serial);
    at_intake(&mut l, a);
    // COM-18 on Coarse always becomes a COM-15 with the same caliber.
    upgrade(&mut l, COARSE);
    let inv = l.world.inventory(a).unwrap();
    let kinds: Vec<_> = inv.items.iter().map(|i| i.1.kind).collect();
    assert!(kinds == [ItemType::GunCOM15] || kinds.is_empty(), "{kinds:?}");
    assert!(i32::from(inv.cur_ammo(ammo)) == i32::from(before) + stored);

    let net = spawn(&mut l, ItemType::Ammo556x45);
    l.world.set_pickup_extra(net, Extra::Ammo(12));
    let old: Vec<u32> = l.world.inventory.pickups.bodies.keys().copied().filter(|&n| n != net).collect();
    upgrade(&mut l, COARSE);
    let mut saved: Vec<_> = l
        .world
        .inventory
        .pickups
        .bodies
        .keys()
        .filter(|n| !old.contains(n))
        .filter_map(|&n| l.world.pickup(n))
        .filter_map(|p| match p.extra {
            Extra::Ammo(n) => Some((p.info.kind, n)),
            _ => None,
        })
        .collect();
    saved.sort_by_key(|s| s.1);
    let target = processor(ItemType::Ammo556x45).unwrap().ammo.unwrap()[0];
    let target = ItemType::from_i32(target).unwrap();
    let (exchanged, change) = exchange_ammo(ItemType::Ammo556x45, target, 12);
    let mut expected = vec![(target, exchanged as u16)];
    if change > 0 {
        expected.push((ItemType::Ammo556x45, change as u16));
    }
    expected.sort_by_key(|s| s.1);
    assert_eq!(saved, expected);
}

#[tokio::test]
async fn intake_uses_rotated_keycard_edges_and_invalidates_previous_lives() {
    let (mut l, id) = lobby(DROPPED).await;
    l.set_role(id, RoleTypeId::Scientist);
    let net = spawn(&mut l, ItemType::KeycardJanitor);
    let c = l.world.scp914.as_ref().unwrap();
    let body = l.world.inventory.pickups.bodies.get_mut(&net).unwrap();
    body.position = c.intake + Vector::x() * (c.extents.x + 0.09);
    assert!(body.overlaps_intake(c.intake, c.extents));
    body.rotation = rapier3d::na::UnitQuaternion::from_axis_angle(&Vector::y_axis(), std::f32::consts::FRAC_PI_2);
    assert!(!body.overlaps_intake(c.intake, c.extents));
    body.previous_owner = Some(id);
    l.set_role(id, RoleTypeId::Scientist);
    assert_eq!(l.world.inventory.pickups.bodies[&net].previous_owner, None);
}

#[tokio::test]
async fn upgraded_and_collected_serials_are_blacklisted() {
    let (mut l, id) = lobby(DROPPED).await;
    let net = spawn(&mut l, ItemType::SCP500);
    let serial = l.world.pickup(net).unwrap().info.serial;
    l.world.complete_pickup(&mut l.server, id, net);
    assert!(l.world.inventory.pickups.blacklisted.contains(&serial));
    let net = spawn(&mut l, ItemType::MicroHID);
    let serial = l.world.pickup(net).unwrap().info.serial;
    upgrade(&mut l, COARSE);
    assert!(l.world.inventory.pickups.blacklisted.contains(&serial));
}
