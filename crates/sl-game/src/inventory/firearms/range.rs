//! Behaviour of the firearms besides the automatic ones of `action`.
use super::*;
use crate::{damage::{DamageHandler, Kind}, roles::RoleTypeId as Role, stats::StatId, test_support::Lobby};

const RELOADERS: [&str; 3] =
    ["AnimationTriggerReloaderModule", "AnimationToggleableReloaderModule", "RevolverClipReloaderModule"];

struct Range {
    l: Lobby,
    a: u32,
    b: u32,
    serial: u16,
    kind: ItemType,
}
impl Range {
    /// A guard holding a full firearm, two metres in front of a Class-D.
    async fn new(kind: ItemType, code: u32) -> Self {
        let config = sl_config::GameConfig { spawn_protect_enabled: false, ..Default::default() };
        let mut l = Lobby::new(3, config).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.world.sessions.get_mut(&a).unwrap().settings.attachments.insert(kind as u8, code);
        l.set_role(a, Role::FacilityGuard);
        l.set_role(b, Role::ClassD);
        l.set_role(l.players[2], Role::Spectator);
        let [x, y, z] = l.server.identity(a).unwrap().position;
        l.server.identity_mut(b).unwrap().position = [x, y + 0.55, z + 2.];
        let serial = l.world.server_add_item_reason(&mut l.server, a, kind, AddReason::AdminCommand, 0).unwrap();
        l.world.cmd_select_item(&mut l.server, a, serial);
        Self { l, a, b, serial, kind }
    }
    fn def(&self) -> &'static Definition {
        definition(self.kind).unwrap()
    }
    fn gun(&self) -> Gun {
        self.l.world.inventory.guns.by_serial[&self.serial]
    }
    fn busy(&mut self) -> bool {
        let c = self.l.world.firearm_ctx(&mut self.l.server, self.a, self.serial).unwrap();
        c.world.inventory.guns.active[&c.serial].busy(&c, "").is_some()
    }
    fn wait(&mut self, time: f32) {
        self.l.world.update_firearms(&mut self.l.server, &[self.a], time);
    }
    fn command(&mut self, module: &str, data: &[u8]) {
        let mut payload = vec![self.def().index(module).unwrap()];
        payload.extend(data);
        self.l.world.process_autosync(&mut self.l.server, self.a, self.serial, self.kind as u8, &payload);
    }
    /// ShotBacktrackData looking along +Z without a primary target.
    fn shoot(&mut self, module: &str, header: &[u8]) {
        let mut data = header.to_vec();
        data.extend([32, 0, 0, 0, 0, 0, 0]);
        data.extend([0; 12]);
        data.extend(1f32.to_le_bytes());
        data.extend([0, 0]);
        self.command(module, &data);
    }
    /// The payloads that one module sent to a player for this firearm.
    fn sent(&mut self, to: usize, module: &str) -> Vec<Vec<u8>> {
        let index = self.def().index(module).unwrap();
        let [lo, hi] = self.serial.to_le_bytes();
        let id = self.l.players[to];
        let all = self.l.outgoing(id, AUTOSYNC);
        all.into_iter().filter(|m| m[2..4] == [lo, hi] && m[6] == index).map(|m| m[7..].to_vec()).collect()
    }
    fn health(&self) -> f32 {
        self.l.world.stats(self.b).unwrap().cur(StatId::Health)
    }
    fn ammo(&self) -> i32 {
        self.l.world.inventory(self.a).unwrap().cur_ammo(self.def().ammo()).into()
    }
}

#[tokio::test]
async fn every_reloadable_firearm_fills_up_from_the_inventory() {
    let mut count = 0;
    for &kind in ItemType::ALL {
        let Some(def) = definition(kind) else {
            continue;
        };
        // SCP-127 only chambers its own magazine.
        let reloader = RELOADERS.into_iter().find(|m| def.index(m).is_some());
        let Some(module) = reloader.filter(|_| def.scp127.is_none()) else {
            continue;
        };
        let mut r = Range::new(kind, 0).await;
        r.wait(3.);
        assert!(!r.busy(), "{kind:?}");
        // Unload, then reload everything that came out.
        let (before, max) = (r.ammo(), def.capacity(r.gun().code));
        let total = r.gun().total();
        assert!(total >= max, "{kind:?} {total}");
        r.command(module, &[1]);
        r.wait(12.);
        // The unload clip of the A7 leaves its chamber loaded.
        let left = i32::from(kind == ItemType::GunA7);
        assert_eq!((r.gun().total(), r.ammo()), (left, before + total - left), "{kind:?}");
        r.command(module, &[0]);
        r.wait(15.);
        assert_eq!(r.ammo() + r.gun().total(), before + total, "{kind:?}");
        assert!(r.gun().total() >= max, "{kind:?} {}", r.gun().total());
        count += 1;
    }
    assert_eq!(count, 12);
}

#[tokio::test]
async fn the_shotgun_fires_both_barrels_and_pumps() {
    let mut r = Range::new(ItemType::GunShotgun, 0).await;
    r.wait(3.);
    assert_eq!((r.gun().barrels, r.gun().stored()), (Some((2, 2)), 12));
    r.l.drain();
    let health = r.health();
    r.shoot(PUMP, &[]);
    r.wait(0.02);
    assert_eq!(r.gun().barrels, Some((1, 1)));
    assert!(r.health() < health);
    assert_eq!(r.sent(1, PUMP), [vec![0, 1, 1], vec![2, 1]]);
    r.shoot(PUMP, &[]);
    r.wait(0.02);
    assert_eq!(r.gun().barrels, Some((1, 1)), "the cooldown holds the second shot");
    r.wait(0.17);
    assert_eq!(r.gun().barrels, Some((0, 0)));
    assert_eq!(r.sent(1, PUMP)[0], [3, 1]);
    r.wait(0.6);
    assert_eq!((r.gun().barrels, r.gun().stored()), (Some((2, 2)), 10));
}

#[tokio::test]
async fn the_revolver_rotates_unless_its_hammer_is_cocked() {
    let mut r = Range::new(ItemType::GunRevolver, 0).await;
    r.wait(2.);
    assert_eq!(r.gun().live(), 6);
    r.l.drain();
    let health = r.health();
    r.command(DOUBLE, &[7]);
    r.command(DOUBLE, &[7]);
    assert_eq!(r.sent(1, DOUBLE).len(), 1, "one pull token per shot");
    r.shoot(DOUBLE, &[6]);
    assert!(r.health() < health);
    assert_eq!((r.gun().live(), r.gun().chambers[0]), (5, 2));
    assert_eq!(r.sent(1, DOUBLE), [[3]]);
    r.shoot(DOUBLE, &[6]);
    assert_eq!(r.gun().live(), 5, "post shot cooldown");
    r.wait(1.);
    r.command(DOUBLE, &[8]);
    r.wait(0.4);
    assert!(r.gun().hammer);
    r.wait(0.5);
    r.l.drain();
    // Cocking already rotated the next round in front of the barrel.
    assert_eq!(r.gun().chambers, [1, 1, 1, 1, 1, 2, 0, 0]);
    r.shoot(DOUBLE, &[6]);
    assert!(!r.gun().hammer);
    assert_eq!(r.gun().chambers, [2, 1, 1, 1, 1, 2, 0, 0]);
}

#[tokio::test]
async fn revolver_roulette_spins_and_bytes_pack_two_bits_per_chamber() {
    let mut r = Range::new(ItemType::GunRevolver, 0).await;
    r.wait(2.);
    r.l.drain();
    r.command("RevolverRouletteModule", &[]);
    assert_eq!(r.sent(1, "RevolverRouletteModule"), [[0u8; 0]]);
    assert!(r.busy());
    r.wait(3.5);
    assert!(!r.busy());
    assert_eq!(r.gun().live(), 6);
    let mut gun = r.gun();
    gun.chambers = [1, 2, 0, 1, 1, 0, 0, 0];
    assert_eq!(gun.cylinder_bytes(), [0b01_00_10_01, 1]);
    gun.chambers = [0; revolver::CHAMBERS];
    assert!(gun.cylinder_bytes().is_empty());
}

#[tokio::test]
async fn spectators_get_animator_snapshots_and_everyone_the_inspection() {
    let mut r = Range::new(ItemType::GunE11SR, 0).await;
    r.wait(3.);
    r.l.drain();
    r.wait(0.01);
    assert_eq!(r.sent(2, extras::SPECTATOR).len(), 1);
    assert!(r.sent(1, extras::SPECTATOR).is_empty());
    r.command("SimpleInspectorModule", &[]);
    assert_eq!(r.sent(1, "SimpleInspectorModule"), [[1]]);
    r.wait(12.);
    assert_eq!(r.sent(1, "SimpleInspectorModule"), [[0]]);
    // A hub that dies later learns the held firearm at once.
    r.l.drain();
    r.l.set_role(r.b, Role::Spectator);
    assert_eq!(r.sent(1, extras::SPECTATOR).len(), 1);
}

#[tokio::test]
async fn flashlights_toggle_with_a_cooldown_and_reset_when_removed() {
    let light = definition(ItemType::GunE11SR).unwrap().attachments_of(FLASHLIGHT).next().unwrap();
    let mut r = Range::new(ItemType::GunE11SR, 1 << light.0).await;
    assert_ne!(r.gun().code & (1 << light.0), 0);
    r.l.drain();
    r.command(FLASHLIGHT, &[]);
    r.command(FLASHLIGHT, &[]);
    assert_eq!(r.sent(1, FLASHLIGHT), [[1]]);
    assert!(r.gun().dark);
    r.l.world.server_remove_item(&mut r.l.server, r.a, r.serial);
    assert_eq!(r.sent(1, FLASHLIGHT), [[0]]);
    assert!(!r.l.world.inventory.guns.active.contains_key(&r.serial));
    assert!(!r.l.world.inventory.guns.instances.contains_key(&r.serial));
}

#[tokio::test]
async fn reflex_sights_take_one_preference_and_reach_spectators_on_change() {
    let sight = definition(ItemType::GunE11SR).unwrap().attachments_of(REFLEX).next().unwrap();
    let mut r = Range::new(ItemType::GunE11SR, 1 << sight.0).await;
    r.l.drain();
    r.command(REFLEX, &[0, 7, 1]);
    r.command(REFLEX, &[0, 9, 1]);
    // Without a workstation a change is refused.
    r.command(REFLEX, &[1, 3, 0]);
    assert_eq!(r.sent(0, REFLEX), [[7, 1]]);
    assert_eq!(r.l.world.inventory.guns.reflex[&(r.serial, sight.0)], 0x107);
}

#[tokio::test]
async fn shots_send_their_impact_and_casings() {
    let mut r = Range::new(ItemType::GunE11SR, 0).await;
    r.wait(3.);
    let [x, y, z] = r.l.server.identity(r.a).unwrap().position;
    r.l.server.identity_mut(r.b).unwrap().position = [x + 30., y, z];
    r.l.world.layout.scene.colliders.insert(
        rapier3d::prelude::ColliderBuilder::cuboid(5., 5., 0.1)
            .translation(rapier3d::prelude::Vector::new(x, y, z + 3.))
            .user_data(crate::layout::geometry::DEFAULT_LAYER),
    );
    let scene = &mut r.l.world.layout.scene;
    scene.queries.update(&scene.colliders);
    r.l.drain();
    r.shoot(AUTO, &[0, 9, 0]);
    r.wait(0.02);
    let impacts = r.sent(1, "ImpactEffectsModule");
    assert_eq!(impacts.iter().map(|m| m[0]).collect::<Vec<_>>(), [1, 0], "tracer, then the bullet hole");
}

#[tokio::test]
async fn the_a7_burns_whoever_stands_at_its_muzzle() {
    use crate::inventory::effects::index::BURNED;
    let mut r = Range::new(ItemType::GunA7, 0).await;
    r.wait(3.);
    let [x, y, z] = r.l.server.identity(r.a).unwrap().position;
    r.l.server.identity_mut(r.b).unwrap().position = [x, y + 0.5, z + 1.25];
    for expected in [10., 20., 20.] {
        r.shoot(AUTO, &[0, 9, 0]);
        r.wait(0.2);
        let effects = r.l.world.get::<crate::state::PlayerEffectsController>(r.b, 2).unwrap();
        let left = effects.time_left(BURNED);
        assert!((left - expected).abs() < 0.3, "{left} {expected}");
    }
}

#[tokio::test]
async fn scp127_ranks_up_regenerates_and_shields_its_owner() {
    let mut r = Range::new(ItemType::GunSCP127, 0).await;
    let (a, serial) = (r.a, r.serial);
    r.l.world.inventory.guns.scp127.forget_damage();
    r.wait(2.);
    assert_eq!(r.l.world.scp127_hume(a), (25., 3.));
    r.l.world.inventory.guns.by_serial.get_mut(&serial).unwrap().mag = 11;
    r.l.world.inventory.guns.instances.get_mut(&serial).unwrap().progress = 0.;
    r.wait(1.01);
    assert_eq!(r.gun().stored(), 12);
    // The tier RPC carries serial, owner, tier and progress.
    r.l.drain();
    r.l.world.scp127_exp(&mut r.l.server, a, serial, 1000.);
    let sent = r.sent(1, TIERS);
    let mut expected = serial.to_le_bytes().to_vec();
    expected.extend(a.to_le_bytes());
    expected.push(1);
    assert_eq!(sent[0][..7], expected[..]);
    assert_eq!(r.gun().stored(), 27, "a new rank grants 15 rounds");
    assert_eq!(r.l.world.scp127_hume(a).0, 35.);
    // Firing pauses the regeneration, damage earns experience.
    r.shoot(AUTO, &[0, 9, 0]);
    r.wait(0.02);
    let stored = r.gun().stored();
    r.wait(1.5);
    assert_eq!(r.gun().stored(), stored);
    r.wait(0.6);
    r.wait(1.);
    assert!(r.gun().stored() > stored);
    // The other owner starts over.
    r.l.world.cmd_drop_item(&mut r.l.server, a, serial, false);
    assert_eq!(r.l.world.scp127_hume(a).0, 0.);
}

#[tokio::test]
async fn a_dropped_disruptor_finishes_its_burst_then_dissolves() {
    for left in [0, 1] {
        let mut r = Range::new(ItemType::ParticleDisruptor, 0).await;
        r.wait(1.);
        r.l.world.inventory.guns.by_serial.get_mut(&r.serial).unwrap().mag = left + 2;
        r.command(DISRUPTOR, &[6, 0]);
        r.wait(0.5);
        r.l.world.cmd_drop_item(&mut r.l.server, r.a, r.serial, false);
        let net = r.l.world.inventory.guns.disruptors[0].net_id();
        assert!(r.l.world.disruptor_locked(net));
        r.l.drain();
        r.wait(0.45);
        assert!(r.sent(1, "DisruptorActionModule").is_empty());
        for _ in 0..4 {
            r.wait(0.2);
        }
        let speed = r.l.world.inventory.pickups.bodies[&net].velocity.norm();
        assert!(speed > 1., "{speed}");
        assert_eq!(r.l.world.disruptor_locked(net), left == 0);
        r.wait(0.7);
        assert_eq!(r.l.world.inventory.pickups.bodies.contains_key(&net), left > 0);
    }
}

#[tokio::test]
async fn an_empty_disruptor_is_destroyed_instead_of_dropped() {
    let mut r = Range::new(ItemType::ParticleDisruptor, 0).await;
    r.l.world.inventory.guns.by_serial.get_mut(&r.serial).unwrap().mag = 1;
    let pickups = r.l.world.inventory.pickups.bodies.len();
    r.l.world.cmd_drop_item(&mut r.l.server, r.a, r.serial, false);
    assert!(r.l.world.inventory(r.a).unwrap().items.get(r.serial).is_none());
    assert_eq!(r.l.world.inventory.pickups.bodies.len(), pickups);
}

/// The lines that SCP-127 said, with their trigger.
fn spoken(r: &mut Range) -> Vec<(u8, u8)> {
    let sent = r.sent(1, voice::MANAGER);
    sent.iter().filter(|m| m[0] == 1).map(|m| (m[1], m[2])).collect()
}

#[tokio::test]
async fn scp127_greets_its_owner_and_says_goodbye() {
    let mut r = Range::new(ItemType::GunSCP127, 0).await;
    let lines = &crate::voice_lines::assets().scp127;
    let greetings = lines.trigger("Scp127GreetingsVoiceTrigger");
    let first = spoken(&mut r);
    assert_eq!((first.len(), first[0].0), (1, greetings));
    // The holster line waits for the weapon to stay away.
    r.l.world.cmd_select_item(&mut r.l.server, r.a, 0);
    for _ in 0..2 {
        r.wait(0.02);
    }
    assert!(spoken(&mut r).is_empty());
    for _ in 0..3 {
        r.wait(0.02);
    }
    let holster = spoken(&mut r);
    assert_eq!((holster.len(), holster[0].0), (1, greetings));
    // An acquaintance gets another greeting.
    r.l.world.cmd_select_item(&mut r.l.server, r.a, r.serial);
    let again = spoken(&mut r);
    assert!(again.len() == 1 && again[0].1 != first[0].1, "{again:?}");
    r.l.world.cmd_drop_item(&mut r.l.server, r.a, r.serial, false);
    assert_eq!(spoken(&mut r).len(), 1);
}

#[tokio::test]
async fn scp127_comments_on_ranks_waves_and_terminations() {
    let mut r = Range::new(ItemType::GunSCP127, 0).await;
    let lines = &crate::voice_lines::assets().scp127;
    spoken(&mut r);
    r.l.world.scp127_exp(&mut r.l.server, r.a, r.serial, 1000.);
    assert_eq!(spoken(&mut r)[0].0, lines.trigger("Scp127OnRankupVoiceTrigger"));
    for faction in [crate::roles::Faction::FoundationStaff, crate::roles::Faction::FoundationEnemy] {
        r.l.world.scp127_wave_announced(&mut r.l.server, faction);
        assert_eq!(spoken(&mut r)[0].0, lines.trigger("Scp127SpawnWaveVoiceTrigger"));
    }
    let (role, choices) = &lines.termination[0];
    let role = Role::from_i8(*role).unwrap();
    r.l.world.scp127_termination_announced(&mut r.l.server, role);
    let said = spoken(&mut r);
    assert_eq!(said[0].0, lines.trigger("Scp127TerminationCommentaryVoiceTrigger"));
    assert!(choices.contains(&said[0].1));
    // It reacts to the death of its owner, then forgets the friendship.
    let h = DamageHandler::new(Kind::Scp1507, -1., r.l.world.footprint(r.a));
    r.l.world.scp127_player_died(&mut r.l.server, r.a, &h);
    assert_eq!(spoken(&mut r)[0].0, lines.trigger("Scp127OnDieVoiceTrigger"));
    r.l.world.scp127_wave_announced(&mut r.l.server, crate::roles::Faction::FoundationStaff);
    assert!(spoken(&mut r).is_empty());
}

#[tokio::test]
async fn held_lights_are_reported_to_the_vision_check() {
    let light = definition(ItemType::GunE11SR).unwrap().attachments_of(FLASHLIGHT).next().unwrap();
    let mut r = Range::new(ItemType::GunE11SR, 1 << light.0).await;
    assert!(r.l.world.emits_light(r.a));
    r.command(FLASHLIGHT, &[]);
    assert!(!r.l.world.emits_light(r.a));
    let lantern = r.l.world.server_add_item(&mut r.l.server, r.a, ItemType::Lantern).unwrap();
    r.l.world.cmd_select_item(&mut r.l.server, r.a, lantern);
    assert!(r.l.world.emits_light(r.a));
    r.l.world.toggle_flashlight(&mut r.l.server, r.a, lantern, false);
    assert!(!r.l.world.emits_light(r.a));
}

#[tokio::test]
async fn grips_follow_the_animations_and_reset_when_holstered() {
    let mut r = Range::new(ItemType::GunE11SR, 0).await;
    r.l.drain();
    r.wait(3.);
    assert_eq!(r.sent(1, action::GRIP).last().unwrap(), &[1]);
    r.command("SimpleInspectorModule", &[]);
    r.wait(4.);
    assert_eq!(r.sent(1, action::GRIP), [[0]]);
    r.l.world.cmd_select_item(&mut r.l.server, r.a, 0);
    assert_eq!(r.sent(1, action::GRIP), [[0]]);
}

#[tokio::test]
async fn spectators_learn_the_reserve_ammo_when_it_changes() {
    const RESERVE: &str = "InventorySystem.Items.Firearms.Ammo.ReserveAmmoSync+ReserveAmmoMessage";
    let mut r = Range::new(ItemType::GunE11SR, 0).await;
    let (b, c) = (r.b, r.l.players[2]);
    let owner = r.l.world.player_id(r.a).unwrap();
    // The spawn loadout holds a second firearm with its own ammo.
    let spare: Vec<u16> = r.l.world.inventory(r.a).unwrap().items.iter().map(|i| i.0).filter(|&s| s != r.serial).collect();
    for serial in spare {
        r.l.world.server_remove_item(&mut r.l.server, r.a, serial);
    }
    r.wait(0.01);
    r.l.drain();
    r.wait(0.01);
    assert!(r.l.outgoing(c, RESERVE).is_empty());
    let ammo = r.def().ammo();
    for (amount, wire) in [(37, 37), (300, 255)] {
        let stock = &mut r.l.world.user_inventory(r.a).ammo;
        stock.retain(|x| x.0 != ammo);
        stock.push((ammo, amount));
        r.wait(0.01);
        assert!(r.l.outgoing(b, RESERVE).is_empty());
        let sent = r.l.outgoing(c, RESERVE);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][2..4], [ammo as u8, wire]);
        assert_eq!(sent[0][4], owner as u8);
    }
    r.l.set_role(b, Role::Spectator);
    assert_eq!(r.l.outgoing(b, RESERVE).len(), 1);
}

#[tokio::test]
async fn every_firearm_can_be_inspected() {
    for &kind in ItemType::ALL {
        let Some(def) = definition(kind).filter(|d| d.index("SimpleInspectorModule").is_some()) else {
            continue;
        };
        let _ = def;
        let mut r = Range::new(kind, 0).await;
        for _ in 0..300 {
            r.wait(1. / 60.);
        }
        r.l.drain();
        r.command("SimpleInspectorModule", &[]);
        assert_eq!(r.sent(1, "SimpleInspectorModule"), [[1]], "{kind:?}");
        for _ in 0..60 {
            r.wait(1. / 60.);
        }
        assert!(r.sent(1, "SimpleInspectorModule").is_empty(), "{kind:?} interrupted its inspection");
        r.l.world.cmd_select_item(&mut r.l.server, r.a, 0);
        assert_eq!(r.sent(1, "SimpleInspectorModule"), [[0]], "{kind:?}");
    }
}

#[tokio::test]
async fn the_flashlight_of_a_map_gun_is_off_until_somebody_takes_it() {
    let kind = ItemType::GunE11SR;
    let def = definition(kind).unwrap();
    let light = def.attachments_of(FLASHLIGHT).next().unwrap();
    let mut r = Range::new(kind, 0).await;
    let guns = &mut r.l.world.inventory;
    let (created, serial) = (guns.next_serial(), guns.next_serial());
    r.l.world.distribute_firearm(&mut r.l.server, created, kind, None);
    r.l.world.inventory.guns.by_serial.get_mut(&created).unwrap().code = def.validate(1 << light.0);
    r.l.world.rename_map_gun(&mut r.l.server, created, serial);
    r.serial = serial;
    assert!(r.gun().dark && r.gun().mag > 1);
    assert_eq!(r.sent(1, FLASHLIGHT), [[1]]);
    r.l.world.server_add_item_reason(&mut r.l.server, r.b, kind, AddReason::PickedUp, serial).unwrap();
    assert!(!r.gun().dark && r.gun().code & (1 << light.0) != 0);
    assert_eq!(r.sent(1, FLASHLIGHT), [[0]]);
}
