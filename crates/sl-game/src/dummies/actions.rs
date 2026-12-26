//! DummyActionCollector: the actions Remote Admin can request from a dummy.
use crate::HashMap;
use super::keys::{Key, Keys, Listener, Press};
use crate::{
    inventory::{dummy::Emulated, ItemType},
    movement::scp953::dummy::FORM_NAMES,
    roles::RoleTypeId as Role,
    World,
};
use sl_core::Server;

/// FpcMouseLook and FpcMotor steps.
const TURNS: [f32; 4] = [1., 10., 45., 180.];
const STEPS: [f32; 4] = [0.05, 0.2, 0.5, 1.5];
/// UpdateFloating of a jump requested between frames.
const JUMP_TIME: f32 = 1. / 60.;
const CANDIES: [&str; 14] = [
    "None", "Rainbow", "Yellow", "Purple", "Red", "Green", "Blue", "Pink", "Orange", "White", "Gray", "Black", "Brown",
    "Evil",
];
const CAMERAS: &str = "Scp079CurrentCameraSync";
const VOICE: &str = "VoiceLineManagerSubroutine";

/// The key emulators of a dummy.
#[derive(Default)]
pub(crate) struct Input {
    /// By SyncIndex of the subroutine.
    abilities: HashMap<u8, Listener>,
    items: HashMap<u16, Emulated>,
}

/// DummyAction.Action.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Act {
    /// AddEntry or RemoveEntry of a subroutine.
    Ability(u8, Key, Press),
    Item(u16, Key, Press),
    Equip(u16),
    Holster,
    Drop(u16),
    /// StatusMessage.StatusType.
    Usable(u16, u8),
    Eat(u16, usize),
    DropCandy(u16, usize),
    /// Horizontal and vertical degrees.
    Look(f32, f32),
    /// Meters to the right and forward.
    Walk(f32, f32),
    Jump,
    Camera(u8, u16),
    Disguise(usize),
    /// Start or stop the test voice lines.
    Voice(u8, bool),
}

/// Names with an action, or categories without one.
#[derive(Default)]
struct List(Vec<(String, Option<Act>)>);
impl List {
    fn category(&mut self, name: impl Into<String>) {
        self.0.push((name.into(), None));
    }
    fn add(&mut self, name: impl Into<String>, act: Act) {
        self.0.push((name.into(), Some(act)));
    }
    /// DummyKeyEmulator.PopulateDummyActions.
    fn keys(&mut self, keys: &Keys, act: impl Fn(Key, Press) -> Act) {
        for (key, press) in keys.actions() {
            self.add(format!("{key:?}->{press:?}"), act(key, press));
        }
    }
}

impl World {
    /// Subroutine classes of the current role in SyncIndex order.
    fn dummy_classes(&self, id: u32) -> &'static [String] {
        let role = self.current_role(id).map(|r| r.role);
        role.and_then(|r| crate::templates::template(r, self.holiday)).map_or(&[], |t| &t.subroutines)
    }

    /// DummyActionCollector.ServerGetActions.
    pub(crate) fn dummy_actions(&self, id: u32) -> Vec<(String, Option<Act>)> {
        let mut list = List::default();
        let input = self.dummies.input.get(&id);
        let held = self.held_serial(id);
        for (serial, item) in self.inventory(id).into_iter().flat_map(|i| i.items.iter()) {
            let kind = item.kind;
            for name in [format!("{kind:?} (#{serial})"), format!("{kind:?} (ANY)")] {
                list.category(name);
                if serial != held && self.item_allow_equip(serial, item) {
                    list.add("Equip", Act::Equip(serial));
                }
                if serial == held && self.item_allow_holster(id, serial, item) {
                    list.add("Holster", Act::Holster);
                }
                if self.item_allow_dropping(id, serial, item) {
                    list.add("Drop", Act::Drop(serial));
                }
                if kind == ItemType::SCP330 {
                    let candies = if serial == held { self.dummy_candies(serial) } else { Vec::new() };
                    let name = |c: &u8| CANDIES.get(usize::from(*c)).copied().unwrap_or("None");
                    for (i, c) in candies.iter().enumerate() {
                        list.add(format!("Scp330Bag->Eat_{i}_{}", name(c)), Act::Eat(serial, i));
                    }
                    for (i, c) in candies.iter().enumerate() {
                        list.add(format!("Scp330Bag->Drop_{i}_{}", name(c)), Act::DropCandy(serial, i));
                    }
                } else if Self::is_usable(kind) {
                    if serial == held {
                        list.add("UsableItem->Start", Act::Usable(serial, 0));
                        list.add("UsableItem->Cancel", Act::Usable(serial, 1));
                    }
                } else if let Some(item) = input.and_then(|i| i.items.get(&serial)) {
                    list.keys(&item.input.keys, |key, press| Act::Item(serial, key, press));
                }
            }
        }
        if self.movement.active(id) {
            list.category("MouseLook");
            for i in TURNS {
                list.add(format!("CurrentHorizontal-{i}"), Act::Look(-i, 0.));
                list.add(format!("CurrentHorizontal+{i}"), Act::Look(i, 0.));
                list.add(format!("CurrentVertical-{i}"), Act::Look(0., -i));
                list.add(format!("CurrentVertical+{i}"), Act::Look(0., i));
            }
            list.category("Motor");
            for d in STEPS {
                list.add(format!("Walk left {d}m"), Act::Walk(-d, 0.));
                list.add(format!("Walk right {d}m"), Act::Walk(d, 0.));
                list.add(format!("Walk forward {d}m"), Act::Walk(0., d));
                list.add(format!("Walk back {d}m"), Act::Walk(0., -d));
            }
            list.category("FpcJumpController");
            list.add("Jump", Act::Jump);
        }
        for (i, class) in self.dummy_classes(id).iter().enumerate() {
            let index = i as u8 + 1;
            if let Some(a) = input.and_then(|i| i.abilities.get(&index)).filter(|a| a.keys.any()) {
                list.category(class);
                list.keys(&a.keys, |key, press| Act::Ability(index, key, press));
            }
            match class.as_str() {
                CAMERAS => {
                    list.category("CameraSwitch");
                    for (label, camera) in self.layout.camera_labels() {
                        list.add(format!("\"{label}\" #{camera}"), Act::Camera(index, camera));
                    }
                }
                "Scp953PolymorphicAbility" => {
                    list.category("Available Disguises");
                    for (form, name) in FORM_NAMES.into_iter().enumerate() {
                        list.add(name, Act::Disguise(form));
                    }
                }
                VOICE if self.current_role(id).is_some_and(|r| r.role == Role::Scp953) => {
                    list.category("Voice Lines");
                    list.add("Start", Act::Voice(index, true));
                    list.add("Stop", Act::Voice(index, false));
                }
                _ => {}
            }
        }
        list.0
    }

    /// Invokes a DummyAction.
    pub(crate) fn run_dummy_action(&mut self, srv: &mut Server, id: u32, act: Act) {
        let input = self.dummies.input.entry(id).or_default();
        match act {
            Act::Ability(index, key, press) => input.abilities.entry(index).or_default().keys.press(key, press),
            Act::Item(serial, key, press) => input.items.entry(serial).or_default().input.keys.press(key, press),
            Act::Voice(index, start) => {
                let a = input.abilities.entry(index).or_default();
                (a.line, a.delay) = (start.then_some(0), 0.);
            }
            Act::Camera(index, camera) => {
                let mut a = input.abilities.remove(&index).unwrap_or_default();
                self.switch_dummy_camera(srv, id, &mut a, camera);
                self.dummies.input.entry(id).or_default().abilities.insert(index, a);
            }
            Act::Equip(serial) => self.server_select_item(srv, id, serial),
            Act::Holster => self.server_select_item(srv, id, 0),
            Act::Drop(serial) => {
                self.server_drop_item(srv, id, serial);
            }
            Act::Usable(serial, status) => self.receive_usable_status(srv, id, status, serial),
            Act::Eat(serial, i) => self.select_candy(srv, id, serial, i),
            Act::DropCandy(serial, i) => self.drop_candy(srv, id, serial, i),
            Act::Look(horizontal, vertical) => self.turn_dummy(id, horizontal, vertical),
            Act::Walk(right, forward) => self.walk_dummy(srv, id, [right, forward]),
            Act::Jump => self.jump_dummy(srv, id, JUMP_TIME),
            Act::Disguise(form) => self.request_dummy_form(srv, id, form),
        }
    }

    /// Update of the subroutines and EquipUpdate of the items of every dummy,
    /// then DummyKeyEmulator.LateUpdate.
    pub(crate) fn update_dummies(&mut self, srv: &mut Server, dt: f32) {
        for id in self.dummy_ids() {
            let mut input = self.dummies.input.remove(&id).unwrap_or_default();
            if self.dummies.reset.remove(&id) {
                input.abilities.clear();
            }
            for (i, class) in self.dummy_classes(id).iter().enumerate() {
                let ability = input.abilities.entry(i as u8 + 1).or_default();
                self.update_dummy_ability(srv, id, class, ability, dt);
                // The role changed under its subroutines.
                if self.dummies.reset.remove(&id) || !self.is_dummy(id) {
                    input.abilities.clear();
                    break;
                }
            }
            let serials: Vec<u16> = self.inventory(id).map_or_else(Vec::new, |i| i.items.iter().map(|i| i.0).collect());
            input.items.retain(|serial, _| serials.contains(serial));
            for serial in serials {
                self.update_dummy_item(srv, id, serial, input.items.entry(serial).or_default(), dt);
            }
            if !self.is_dummy(id) {
                continue;
            }
            for a in input.abilities.values_mut() {
                a.keys.late_update();
            }
            for item in input.items.values_mut() {
                item.input.keys.late_update();
            }
            self.dummies.input.insert(id, input);
        }
    }

    /// ActionDummyCommand for one dummy: the number of invoked actions.
    pub(crate) fn request_dummy_action(&mut self, srv: &mut Server, id: u32, module: &str, action: &str) -> usize {
        let mut count = 0;
        let mut selected = false;
        for (name, act) in self.dummy_actions(id) {
            let name = name.replace(' ', "_");
            match act {
                None => selected = name == module,
                Some(act) if selected && name == action => {
                    self.run_dummy_action(srv, id, act);
                    count += 1;
                }
                Some(_) => {}
            }
        }
        count
    }

    /// RaDummyActions.GatherData.
    pub(crate) fn dummy_actions_panel(&self) -> Option<String> {
        let ids = self.dummy_ids();
        if ids.is_empty() {
            return None;
        }
        let mut text = String::from("$9 $9 ");
        for id in ids {
            text += &format!("***{id},");
            for (name, act) in self.dummy_actions(id) {
                if act.is_none() {
                    text += "___";
                }
                text += &name;
                text.push(',');
            }
        }
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{round::CommandSender, test_support::Lobby};
    use rapier3d::prelude::Vector;

    /// A dummy with a role in the lobby of `players`.
    async fn dummy(players: usize, role: Role) -> (Lobby, u32) {
        let mut l = Lobby::new(players, Default::default()).await;
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, role);
        frame(&mut l);
        (l, n)
    }
    fn frame(l: &mut Lobby) {
        l.server.begin_frame();
        l.world.update_dummies(&mut l.server, 0.02);
    }
    /// Frames in real time, as the cooldowns read the server's clock.
    fn frames_until(l: &mut Lobby, done: impl Fn(&Lobby) -> bool) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while !done(l) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
            frame(l);
        }
        done(l)
    }
    fn action(l: &mut Lobby, n: u32, module: &str, name: &str) -> (bool, String) {
        let id = format!("{}.", l.world.player_id(n).unwrap());
        let args = ["action", &id, module, name];
        l.world.player_command(&mut l.server, CommandSender::Console, "dummy", &args).unwrap()
    }
    fn run(l: &mut Lobby, n: u32, module: &str, name: &str) {
        let reply = action(l, n, module, name);
        assert_eq!(reply, (true, "Action requested on 1 dummy!".into()), "{module} {name}");
    }
    /// The action names of a category.
    fn names(l: &Lobby, n: u32, category: &str) -> Option<Vec<String>> {
        let list = l.world.dummy_actions(n);
        let at = list.iter().position(|(name, act)| act.is_none() && name == category)?;
        Some(list[at + 1..].iter().take_while(|a| a.1.is_some()).map(|a| a.0.clone()).collect())
    }

    #[tokio::test]
    async fn items_are_equipped_used_and_dropped() {
        let (mut l, n) = dummy(1, Role::ClassD).await;
        let kit = l.world.server_add_item(&mut l.server, n, ItemType::Medkit).unwrap();
        let bag = format!("Medkit (#{kit})");
        assert_eq!(names(&l, n, &bag).unwrap(), ["Equip", "Drop"]);
        assert_eq!(names(&l, n, &bag), names(&l, n, "Medkit (ANY)"));
        let none = (true, "Action requested on 0 dummies!".into());
        assert_eq!(action(&mut l, n, "Medkit_(ANY)", "Holster"), none);
        assert_eq!(action(&mut l, n, "Medkit (ANY)", "Equip"), none, "spaces are compared as underscores");
        let real = l.players[0];
        assert_eq!(action(&mut l, real, "Motor", "Walk_left_0.5m"), none);
        run(&mut l, n, "Medkit_(ANY)", "Equip");
        assert_eq!(l.world.held_serial(n), kit);
        assert_eq!(names(&l, n, &bag).unwrap(), ["Holster", "Drop", "UsableItem->Start", "UsableItem->Cancel"]);
        run(&mut l, n, &format!("Medkit_(#{kit})"), "Holster");
        assert_eq!(l.world.held_serial(n), 0);
        run(&mut l, n, "Medkit_(ANY)", "Drop");
        assert_eq!(names(&l, n, &bag), None);
    }

    #[tokio::test]
    async fn a_held_trigger_empties_the_magazine_until_released() {
        let (mut l, n) = dummy(1, Role::FacilityGuard).await;
        let kind = ItemType::GunFSP9;
        let items = &l.world.inventory(n).unwrap().items;
        let gun = items.iter().find(|(_, i)| i.kind == kind).unwrap().0;
        run(&mut l, n, "GunFSP9_(ANY)", "Equip");
        let ammo = |l: &Lobby| l.world.stored_ammo(gun, kind).unwrap().1;
        let full = ammo(&l);
        let category = format!("GunFSP9 (#{gun})");
        let listed = |l: &Lobby| names(l, n, &category).unwrap().contains(&"Shoot->Click".to_owned());
        assert!(!listed(&l));
        let step = |l: &mut Lobby, done: &dyn Fn(&Lobby) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !done(l) && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(5));
                l.server.begin_frame();
                l.world.update_firearms(&mut l.server, &[n], 0.02);
                l.world.update_dummies(&mut l.server, 0.02);
            }
            done(l)
        };
        assert!(step(&mut l, &listed));
        // The draw animation ends before the first shot.
        run(&mut l, n, "GunFSP9_(ANY)", "Shoot->Hold");
        assert!(step(&mut l, &|l| ammo(l) <= full - 3), "{} of {full}", ammo(&l));
        assert!(names(&l, n, &category).unwrap().contains(&"Shoot->Release".to_owned()));
        run(&mut l, n, "GunFSP9_(ANY)", "Shoot->Release");
    }

    #[tokio::test]
    async fn scp_keys_attack_the_enemy_in_front() {
        for (role, class) in [(Role::Scp0492, "ZombieAttackAbility"), (Role::Scp049, "Scp049AttackAbility")] {
            let (mut l, n) = dummy(1, role).await;
            let victim = l.players[0];
            l.set_role(victim, Role::ClassD);
            assert_eq!(names(&l, n, class).unwrap(), ["Shoot->Click", "Shoot->Hold"]);
            l.server.identity_mut(victim).unwrap().position = [0., 500., 0.8];
            l.look_along(n, Vector::new(0., 500.6, 0.), Vector::z());
            // The doctor's first touch only causes a cardiac arrest.
            let state = |l: &Lobby| {
                let effects = l.world.get::<crate::state::PlayerEffectsController>(victim, 2).unwrap().values.to_vec();
                (l.world.stats(victim).unwrap().cur(crate::stats::StatId::Health), effects)
            };
            let before = state(&l);
            let hurt = |l: &Lobby| state(l) != before;
            run(&mut l, n, class, "Shoot->Click");
            assert!(frames_until(&mut l, hurt), "{class}");
        }
    }

    #[tokio::test]
    async fn the_computer_lists_and_switches_cameras() {
        let (mut l, n) = dummy(1, Role::Scp079).await;
        let list = names(&l, n, "CameraSwitch").unwrap();
        assert!(list.len() > 20 && list.iter().all(|c| c.starts_with('"') && !c.starts_with("\"\"")), "{list:?}");
        assert!(names(&l, n, "MouseLook").is_none());
        l.world.tick_computer(&mut l.server, n, 100.);
        let zone = l.world.computer_camera(n).unwrap().zone;
        let from = l.world.computer_camera(n).unwrap().position;
        let labels: Vec<_> = l.world.layout.camera_labels().map(|(label, id)| (label.to_owned(), id)).collect();
        let (label, id) = labels.iter().find(|c| {
            let camera = l.world.layout.camera(c.1).unwrap();
            camera.zone == zone && camera.position != from
        }).unwrap().clone();
        let to = l.world.layout.camera(id).unwrap().position;
        run(&mut l, n, "CameraSwitch", &format!("\"{label}\" #{id}").replace(' ', "_"));
        assert_eq!(l.world.computer_camera(n).unwrap().position, from, "the switch takes time");
        assert!(frames_until(&mut l, |l| l.world.computer_camera(n).unwrap().position == to));
        assert_eq!(names(&l, n, "Scp079TeslaAbility").unwrap(), ["Shoot->Click", "Shoot->Hold"]);
    }

    #[tokio::test]
    async fn movement_actions_turn_walk_and_jump() {
        let (mut l, n) = dummy(1, Role::ClassD).await;
        assert_eq!(names(&l, n, "MouseLook").unwrap().len(), 16);
        assert_eq!(names(&l, n, "Motor").unwrap()[4], "Walk left 0.2m");
        assert_eq!(names(&l, n, "FpcJumpController").unwrap(), ["Jump"]);
        let yaw = |l: &Lobby| {
            let forward = l.world.camera_pose(&l.server, n).unwrap().1 * Vector::z();
            forward.x.atan2(forward.z).to_degrees()
        };
        let before = yaw(&l);
        run(&mut l, n, "MouseLook", "CurrentHorizontal+45");
        assert!(((yaw(&l) - before).rem_euclid(360.) - 45.).abs() < 0.1);
        run(&mut l, n, "MouseLook", "CurrentHorizontal-45");
        run(&mut l, n, "FpcJumpController", "Jump");
        assert!(l.world.motor_velocity(n)[1] > 1.);
    }

    #[tokio::test]
    async fn a_role_change_drops_the_listeners_of_its_subroutines() {
        let (mut l, n) = dummy(1, Role::Scp049).await;
        run(&mut l, n, "Scp049CallAbility", "Reload->Hold");
        frame(&mut l);
        assert_eq!(names(&l, n, "Scp049CallAbility").unwrap(), ["Reload->Click", "Reload->Release"]);
        l.set_role(n, Role::Scp173);
        frame(&mut l);
        assert_eq!(names(&l, n, "Scp049CallAbility"), None);
        l.set_role(n, Role::Scp049);
        frame(&mut l);
        assert_eq!(names(&l, n, "Scp049CallAbility").unwrap()[1], "Reload->Hold");
        l.world.destroy_dummy(&mut l.server, n);
        assert!(l.world.dummies.input.is_empty() && l.world.dummies.reset.is_empty());
    }

    #[tokio::test]
    async fn the_fox_lists_disguises_and_voice_lines() {
        let (mut l, n) = dummy(1, Role::Scp953).await;
        assert_eq!(names(&l, n, "Available Disguises").unwrap().len(), 16);
        assert_eq!(names(&l, n, "Voice Lines").unwrap(), ["Start", "Stop"]);
        run(&mut l, n, "Voice_Lines", "Start");
        l.drain();
        frame(&mut l);
        let listener = l.world.dummies.input[&n].abilities.values().find(|a| a.line.is_some()).unwrap();
        assert_eq!(listener.line, Some(1));
        run(&mut l, n, "Voice_Lines", "Stop");
        assert!(l.world.dummies.input[&n].abilities.values().all(|a| a.line.is_none()));
    }

    #[tokio::test]
    async fn the_panel_lists_every_dummy() {
        let mut l = Lobby::new(1, Default::default()).await;
        assert_eq!(l.world.dummy_actions_panel(), None);
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, Role::ClassD);
        let text = l.world.dummy_actions_panel().unwrap();
        let start = format!("$9 $9 ***{n},___MouseLook,CurrentHorizontal-1,CurrentHorizontal+1,CurrentVertical-1,");
        assert!(text.starts_with(&start) && text.ends_with("___FpcJumpController,Jump,"), "{text}");
    }
}
