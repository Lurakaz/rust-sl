//! What a plugin finds at the end of a ray.
use super::*;
use crate::layout::geometry::INTERACTABLE;
use api_types::*;
use rapier3d::prelude::{ColliderHandle, Vector};

/// What somebody hits who shoots at the middle of a collider, from each side that is free.
fn shots(l: &mut Lobby, collider: ColliderHandle) -> Vec<Target> {
    let c = &l.world.layout.scene.colliders[collider];
    let half = c.shape().compute_local_aabb().half_extents();
    let center = c.compute_aabb().center().coords;
    let axes: Vec<_> = (0..6).map(|i| {
        let mut axis = Vector::zeros();
        axis[i / 2] = if i % 2 == 0 { 1. } else { -1. };
        (c.position().rotation * axis, half[i / 2])
    }).collect();
    let aim = |(axis, half): (Vector<f32>, f32)| {
        let from = <[f32; 3]>::from(center + axis * (half + 0.3));
        map::target(from.into(), <[f32; 3]>::from(-axis).into(), 0.6, None).map(|(target, _)| target)
    };
    l.plugin(|| axes.into_iter().filter_map(aim).collect())
}
fn interactables(l: &Lobby) -> Vec<ColliderHandle> {
    let colliders = l.world.layout.scene.colliders.iter();
    colliders.filter(|(_, c)| c.user_data & INTERACTABLE != 0).map(|(h, _)| h).collect()
}
async fn facility() -> Lobby {
    let mut l = lobby(2).await;
    l.world.place_spawnables(&mut l.server);
    l
}

#[tokio::test]
async fn rays_find_the_buttons_of_doors() {
    let mut l = facility().await;
    let (mut hit, mut missed) = (std::collections::BTreeSet::new(), Vec::new());
    for h in interactables(&l) {
        let Some(d) = (l.world.layout.scene.layer(h) == 9).then(|| l.world.button_door(h)).flatten() else { continue };
        if shots(&mut l, h).contains(&Target::DoorButton(Door(d as u32))) {
            hit.insert(d);
        } else {
            missed.push((d, l.world.layout.scene.colliders[h].compute_aabb().center()));
        }
    }
    missed.retain(|m| !hit.contains(&m.0));
    println!("{} doors, missed {missed:?}", hit.len());
    assert!(hit.len() > 60 && missed.len() * 20 < hit.len(), "{} {}", hit.len(), missed.len());
}

#[tokio::test]
async fn rays_find_the_panels_of_lifts() {
    let mut l = facility().await;
    let mut panels: HashMap<usize, Vec<ColliderHandle>> = Default::default();
    let all: Vec<_> = l.world.layout.scene.colliders.iter().map(|(h, _)| h).collect();
    for h in all {
        if let Some(lift) = l.world.layout.panel_lift(h) {
            panels.entry(lift).or_default().push(h);
        }
    }
    for lift in 0..l.world.layout.elevators.len() {
        let expected = l.world.layout.elevators[lift].panel_points();
        let found = panels.remove(&lift).unwrap_or_default();
        println!("group {}: {} colliders for {expected} panels", l.world.layout.elevators[lift].group, found.len());
        // Two stops on the surface have the same panel twice.
        assert!((expected..=expected + 1).contains(&found.len()));
        for h in found {
            let shots = shots(&mut l, h);
            assert!(shots.contains(&Target::ElevatorPanel(Elevator(lift as u32))), "{lift} {shots:?}");
        }
    }
}

#[tokio::test]
async fn rays_find_the_doors_of_lockers() {
    let mut l = facility().await;
    let handles = interactables(&l);
    let mut kinds: std::collections::BTreeMap<LockerKind, usize> = Default::default();
    for n in 0..l.world.inventory.lockers.count() {
        let locker = Locker(n as u32);
        let kind = l.plugin(|| locker.kind());
        *kinds.entry(kind).or_default() += 1;
        let chambers = l.plugin(|| (0..locker.chambers()).filter(|&c| locker.can_interact(c)).collect::<Vec<_>>());
        for chamber in chambers {
            let mine: Vec<_> = handles.iter().filter_map(|&h| {
                let (at, c, keypad) = l.world.inventory.lockers.button(h)?;
                ((at, c) == (n, chamber as usize)).then_some((h, keypad))
            }).collect();
            if kind == LockerKind::MicroHid {
                assert!(mine.is_empty());
                continue;
            }
            assert!(!mine.is_empty(), "{kind} {n} {chamber}");
            let open = |keypad| Target::Locker { locker, chamber, keypad };
            let hit: Vec<_> = mine.iter().map(|&(h, keypad)| (keypad, shots(&mut l, h))).collect();
            let reached = |keypad| hit.iter().any(|(_, shots)| shots.contains(&open(keypad)));
            assert!(reached(false), "{kind} {n} {chamber} {hit:?}");
            assert_eq!(reached(true), kind == LockerKind::Pedestal, "{kind} {n} {chamber} {hit:?}");
        }
    }
    println!("{kinds:?}");
    assert!(kinds.len() >= 8, "{kinds:?}");
    assert_eq!(l.plugin(|| Locker(9999).kind()), LockerKind::Standard);
}

/// The door of a locker moves away from where it was when its collider got its number.
#[tokio::test]
async fn rays_still_know_the_door_of_an_open_locker() {
    let mut l = facility().await;
    let handles = interactables(&l);
    let count = l.world.inventory.lockers.count();
    let n = (0..count).find(|&n| l.world.inventory.lockers.sort(n) == Some(LockerKind::WeaponGrid)).unwrap();
    let locker = Locker(n as u32);
    let door = *handles.iter().find(|&&h| l.world.inventory.lockers.button(h) == Some((n, 0, false))).unwrap();
    let center = |l: &Lobby| l.world.layout.scene.colliders[door].compute_aabb().center();
    let closed = center(&l);
    l.plugin(|| locker.set_open(0, true));
    assert!(!l.plugin(|| locker.can_interact(0)));
    for _ in 0..100 {
        crate::Game::update(&mut l.world, &mut l.server, 0.05);
        l.server.begin_frame();
        l.drain();
    }
    assert!((center(&l) - closed).norm() > 0.1);
    assert!(l.plugin(|| locker.can_interact(0) && locker.is_open(0)));
    let shots = shots(&mut l, door);
    assert!(shots.contains(&Target::Locker { locker, chamber: 0, keypad: false }), "{shots:?}");
}

#[tokio::test]
async fn rays_find_players_pickups_and_the_warhead() {
    let mut l = facility().await;
    let (a, b) = (l.players[0], l.players[1]);
    l.set_role(a, Role::NtfCaptain);
    l.set_role(b, Role::ClassD);
    let (_, from, dir) = l.world.breakable_door();
    l.server.identity_mut(b).unwrap().position = from.into();
    let at = from + dir * -0.9;
    let (eyes, forward) = (Vec3::from(<[f32; 3]>::from(at)), Vec3::from(<[f32; 3]>::from(dir)));
    let look = |l: &mut Lobby, ignore| l.plugin(|| map::target(eyes, forward, 10., ignore));
    let (target, hit) = look(&mut l, Some(Player(a))).unwrap();
    assert_eq!(target, Target::Player(Player(b)));
    assert!(hit.distance > 0.3 && hit.distance < 0.9, "{hit:?}");
    // The door is behind the player.
    let (target, hit) = look(&mut l, Some(Player(b))).unwrap();
    assert!(matches!(target, Target::Door(_)), "{target:?}");
    assert!(hit.distance > 1.5 && hit.normal.dot(forward) < -0.5, "{hit:?}");

    let middle = <[f32; 3]>::from(at + dir * 0.3);
    let pickup = l.plugin(|| Pickup::spawn(ItemType::GrenadeHE, middle.into()));
    let (target, hit) = look(&mut l, None).unwrap();
    assert_eq!(target, Target::Pickup(pickup));
    assert!(hit.distance > 0.1 && hit.distance < 0.3 && hit.normal.dot(forward) < 0., "{hit:?}");
    assert!(!l.plugin(|| pickup.is_live()));
    let short = l.plugin(|| map::target(eyes, forward, 0.1, None));
    assert_eq!(short, None);

    let mut found = Vec::new();
    for h in interactables(&l) {
        found.extend(shots(&mut l, h).into_iter().filter(|t| matches!(t, Target::WarheadStart | Target::WarheadStop)));
    }
    assert!(found.contains(&Target::WarheadStart) && found.contains(&Target::WarheadStop), "{found:?}");
}

#[tokio::test]
async fn shot_at_things_answer() {
    let mut l = facility().await;
    let at = Vec3::from(l.world.layout.elevators[0].position());
    let spawn = |l: &mut Lobby, kind| l.plugin(|| Pickup::spawn(kind, at));
    let vase = spawn(&mut l, ItemType::SCP244a);
    l.plugin(|| vase.shatter());
    assert!(l.world.scp244_model_destroyed(vase.0));
    // Nothing happens to other items.
    let medkit = spawn(&mut l, ItemType::Medkit);
    l.plugin(|| medkit.shatter());
    assert!(l.plugin(|| medkit.exists()));

    let player = Player(l.players[0]);
    l.set_role(player.0, Role::NtfCaptain);
    l.plugin(|| player.clear_items());
    let penetration = |l: &mut Lobby, kind| {
        let item = l.plugin(|| player.give_item(kind));
        l.plugin(|| item.penetration())
    };
    let rifle = penetration(&mut l, ItemType::GunE11SR);
    let pistol = penetration(&mut l, ItemType::GunCOM15);
    println!("E-11 {rifle}, COM-15 {pistol}");
    assert!(0. <= pistol && pistol < rifle && rifle < 1.);
    assert_eq!(penetration(&mut l, ItemType::ParticleDisruptor), 1.);
    assert_eq!(penetration(&mut l, ItemType::Medkit), 0.);
    assert_eq!(l.plugin(warhead::cooldown), 0.);
}
