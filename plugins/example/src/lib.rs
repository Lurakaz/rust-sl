//! An example plugin: greetings, kill streaks, a command, a timer and a menu.
use sl_plugin::prelude::*;
use std::collections::HashMap;

/// `config.toml`. Every key starts with the value of `default`.
#[derive(Serialize, Deserialize)]
pub struct Config {
    /// `{name}` becomes the name of the player.
    greeting: String,
    /// How many kills without dying C.A.S.S.I.E. talks about.
    streak: u32,
    tips: Vec<String>,
    tip_seconds: f32,
    /// Items every Class-D gets on top of the usual ones.
    class_d_items: Vec<ItemType>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            greeting: "<color=yellow>Welcome, {name}!</color>".into(),
            streak: 5,
            tips: vec!["Press T to throw an item.".into(), "SCP-914 is in light containment.".into()],
            tip_seconds: 120.,
            class_d_items: vec![ItemType::Coin],
        }
    }
}

pub struct Example {
    config: Config,
    /// Kills without dying, by user id.
    streaks: HashMap<String, u32>,
    next_tip: usize,
}

const HEAL: i32 = 1;

impl Plugin for Example {
    type Config = Config;

    fn enable(config: Config, hooks: &mut Hooks<Self>) -> Result<Self> {
        hooks.on(Self::joined);
        hooks.on(Self::died);
        hooks.on(Self::setting);
        hooks.on(|p, e: &mut PlayerReceivingLoadout| {
            if e.player.role() == RoleTypeId::ClassD {
                e.items.extend(&p.config.class_d_items);
            }
        });
        // Doors never close on dummies.
        hooks.on(|_, e: &mut PlayerInteractingDoor| {
            if e.player.is_dummy() {
                e.can_open = true;
            }
        });
        hooks.on(|p, _: &mut RoundRestarted| p.streaks.clear());

        hooks.command(
            Command::new("size")
                .description("Changes the size of players")
                .usage("<player> <size>")
                .permission("example.size"),
            |_, call| {
                let (players, size) = (call.players(0)?, call.parse::<f32>(1, "size")?);
                if !(0.1..=5.).contains(&size) {
                    return Err("The size goes from 0.1 to 5.".into());
                }
                for player in &players {
                    player.set_scale(Vec3::ONE * size);
                }
                Ok(format!("Changed the size of {} player(s).", players.len()))
            },
        );
        hooks.command(Command::new("streak").description("Shows your kill streak").client_only(), |p, call| {
            let player = call.player.ok_or("Only players have one.")?;
            Ok(format!("{} kill(s)", p.streaks.get(&player.user_id()).unwrap_or(&0)))
        });

        settings::define(vec![
            Setting::header("Example"),
            Setting::keybind(HEAL, "Use a medkit at once", 'h').hint("Needs a medkit."),
        ]);
        if !config.tips.is_empty() {
            timer::every(config.tip_seconds, Self::tip);
        }
        info!("the streak announcement needs {} kills", config.streak);
        Ok(Self { config, streaks: HashMap::new(), next_tip: 0 })
    }

    fn disable(&mut self) {
        info!("bye");
    }
}

impl Example {
    fn joined(&mut self, e: &mut PlayerJoined) {
        let text = self.config.greeting.replace("{name}", &e.player.name());
        e.player.broadcast(&text, 8, false);
    }

    fn died(&mut self, e: &mut PlayerDied) {
        self.streaks.remove(&e.player.user_id());
        let Some(attacker) = e.attacker.filter(|a| *a != e.player) else { return };
        // Players with Do Not Track must not have anything stored.
        if attacker.do_not_track() {
            return;
        }
        let kills = self.streaks.entry(attacker.user_id()).or_default();
        *kills += 1;
        if *kills == self.config.streak {
            cassie::say("danger", Some(&format!("{} has {kills} kills", attacker.name())), true);
        }
    }

    fn setting(&mut self, e: &mut PlayerChangedSetting) {
        if e.id == HEAL && e.answer == SettingAnswer::Keybind(true) {
            if let Some(medkit) = e.player.items().into_iter().find(|i| i.kind() == ItemType::Medkit) {
                medkit.remove();
                e.player.heal(65.);
            }
        }
    }

    fn tip(&mut self) {
        let tip = &self.config.tips[self.next_tip % self.config.tips.len()];
        self.next_tip += 1;
        for player in Player::all() {
            player.hint(tip, 6.);
        }
    }
}

sl_plugin::export_plugin!(Example, "Example");
