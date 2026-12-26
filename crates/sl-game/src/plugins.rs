//! The game's side of the plugin API of `sl_plugin`.
//!
//! The game shows its events to the plugins with [`tell!`] and [`ask!`]. Plugins answer with
//! calls: questions run at once on an [`Access`], and changes wait in a queue until the game is
//! done with what it is doing, so no event handler pulls the floor from under its caller.
use crate::{HashMap, World};
use sl_core::Server;
use sl_plugin::{
    abi::Tick,
    api::{self, Player},
    command::{Command, CommandCall, CommandOrigin},
    events::{self as ev, Event},
    host::{Caller, Permitted, Plugins as Host},
};
use std::collections::VecDeque;

mod facility;
mod items;
mod player;
pub(crate) use player::{finite, fit, point};
mod server;
mod target;
#[cfg(test)]
pub(crate) mod tests;
mod toys;

/// Shows something that happened to the plugins. The fields are only computed for listeners.
macro_rules! tell {
    ($world:expr, $srv:expr, $name:ident { $($fields:tt)* }) => {
        if $world.wants::<sl_plugin::events::$name>() {
            let mut event = sl_plugin::events::$name { $($fields)* };
            $world.emit($srv, &mut event);
        }
    };
}
/// Asks the plugins about something that is about to happen. False if one of them objects.
macro_rules! allowed {
    ($world:expr, $srv:expr, $name:ident { $($fields:tt)* }) => {
        !$world.wants::<sl_plugin::events::$name>() || {
            let mut event = sl_plugin::events::$name { allowed: true, $($fields)* };
            $world.emit($srv, &mut event);
            event.allowed
        }
    };
}
/// Like [`allowed!`], for events with fields plugins can change. `None` if one objects.
macro_rules! ask {
    ($world:expr, $srv:expr, $name:ident { $($fields:tt)* }) => {{
        let mut event = sl_plugin::events::$name { allowed: true, $($fields)* };
        if $world.wants::<sl_plugin::events::$name>() {
            $world.emit($srv, &mut event);
        }
        event.allowed.then_some(event)
    }};
}

// Needs the macros above.
mod watch;

/// How many changes and events one frame runs. Plugins that answer their own events would
/// never let it end otherwise.
const JOBS: usize = 20_000;
/// PlayerPermissions.ServerConsoleCommands.
const CONSOLE_COMMANDS: u64 = 1 << 16;

enum Job {
    /// A change a plugin asked for, with its arguments.
    Change(u32, Vec<u8>),
    /// An event that could not be shown when it happened.
    Event(usize, Vec<u8>),
}

#[derive(Default)]
pub(crate) struct Plugins {
    /// Absent while it runs a handler.
    host: Option<Box<dyn Host>>,
    listened: Vec<bool>,
    commands: Vec<Command>,
    permitted: Option<Permitted>,
    queue: VecDeque<Job>,
    round: u32,
    /// What players did in the last frame, for the events about changes of it.
    seen: HashMap<u32, watch::Seen>,
    facility: watch::Facility,
    /// Where the dummies plugins control walk to, in metres per second.
    walks: HashMap<u32, [f32; 2]>,
}
impl Plugins {
    /// What the next round keeps.
    pub fn carry(&mut self) -> Self {
        Self {
            host: self.host.take(),
            listened: std::mem::take(&mut self.listened),
            commands: std::mem::take(&mut self.commands),
            permitted: self.permitted.take(),
            round: self.round + 1,
            ..Default::default()
        }
    }
}

/// Answers the calls of plugins.
pub(crate) struct Access<'a> {
    pub world: &'a mut World,
    pub srv: &'a mut Server,
}
impl api::Host for Access<'_> {}
impl Caller for Access<'_> {
    fn call(&mut self, id: u32, args: &[u8], out: &mut Vec<u8>) -> bool {
        match api::is_change(id) {
            Some(true) => {
                self.world.plugins.queue.push_back(Job::Change(id, args.to_vec()));
                true
            }
            Some(false) => api::dispatch(self, id, args, out),
            None => false,
        }
    }
}

impl World {
    fn tick(&self, srv: &Server) -> Tick {
        Tick { now: srv.local_time(), round: self.plugins.round }
    }
    /// Lets the plugins do something. `None` while one of them already does.
    fn with_plugins<T>(&mut self, srv: &mut Server, f: impl FnOnce(&mut dyn Host, &mut dyn Caller) -> T) -> Option<T> {
        let mut host = self.plugins.host.take()?;
        let result = f(&mut *host, &mut Access { world: self, srv });
        self.plugins.host = Some(host);
        Some(result)
    }

    /// Loads the plugins.
    pub fn start_plugins(&mut self, srv: &mut Server, host: Box<dyn Host>) {
        self.plugins.host = Some(host);
        self.reload_plugins(srv);
    }
    /// Stops the plugins and loads what is in the folders now.
    pub(crate) fn reload_plugins(&mut self, srv: &mut Server) {
        let tick = self.tick(srv);
        self.with_plugins(srv, |host, server| host.reload(tick, server));
        self.refresh_listeners();
        self.run_plugin_jobs(srv);
    }
    pub(crate) fn refresh_listeners(&mut self) {
        if let Some(host) = &self.plugins.host {
            self.plugins.listened = host.listened();
            self.plugins.commands = host.commands();
            self.plugins.permitted = Some(host.permissions());
        }
    }
    /// The process is about to end.
    pub fn stop_plugins(&mut self, srv: &mut Server) {
        tell!(self, srv, ServerShutdown {});
        self.run_plugin_jobs(srv);
        self.with_plugins(srv, |host, server| host.stop(server));
        self.refresh_listeners();
        self.run_plugin_jobs(srv);
    }
    /// Whether a plugin wants to see who asks to join.
    pub fn plugins_ask_who_joins(&self) -> bool {
        self.wants::<ev::PlayerPreAuthenticating>()
    }
    /// Asks the plugins about somebody who wants to join. The error is what the client shows.
    pub fn may_join(&mut self, srv: &mut Server, user_id: &str, ip: &str, country: &str) -> Result<(), String> {
        let mut event = ev::PlayerPreAuthenticating {
            user_id: user_id.into(),
            ip_address: ip.into(),
            country: country.into(),
            reason: "You are not allowed to join this server.".into(),
            allowed: true,
        };
        self.emit(srv, &mut event);
        if event.allowed { Ok(()) } else { Err(event.reason) }
    }
    pub(crate) fn describe_plugins(&self) -> String {
        self.plugins.host.as_ref().map_or_else(|| "This server runs without plugins.".into(), |h| h.describe())
    }

    /// Whether a plugin listens to an event.
    pub(crate) fn wants<E: Event>(&self) -> bool {
        self.plugins.listened.get(E::INDEX).copied().unwrap_or(false)
    }
    /// Shows an event to the plugins and takes over what they changed.
    pub(crate) fn emit<E: Event>(&mut self, srv: &mut Server, event: &mut E) {
        let Ok(mut data) = postcard::to_stdvec(event) else { return };
        if self.with_plugins(srv, |host, server| host.emit(E::INDEX, &mut data, server)).is_some() && E::MUTABLE {
            if let Ok(changed) = postcard::from_bytes(&data) {
                *event = changed;
            }
        }
    }
    /// Shows an event later in the frame, for places without a [`Server`] at hand.
    pub(crate) fn tell_later<E: Event>(&mut self, event: impl FnOnce(&World) -> E) {
        if self.wants::<E>() {
            if let Ok(data) = postcard::to_stdvec(&event(self)) {
                self.plugins.queue.push_back(Job::Event(E::INDEX, data));
            }
        }
    }

    /// Makes the changes plugins asked for.
    pub(crate) fn run_plugin_jobs(&mut self, srv: &mut Server) {
        for _ in 0..JOBS {
            let Some(job) = self.plugins.queue.pop_front() else { return };
            match job {
                Job::Change(id, args) => {
                    api::dispatch(&mut Access { world: self, srv }, id, &args, &mut Vec::new());
                    srv.use_net_id(None);
                }
                Job::Event(index, mut data) => {
                    self.with_plugins(srv, |host, server| host.emit(index, &mut data, server));
                }
            }
        }
        tracing::warn!("Plugins asked for more than {JOBS} changes in one frame. {} have to wait.", self.plugins.queue.len());
    }
    /// The last thing of a frame.
    pub(crate) fn update_plugins(&mut self, srv: &mut Server, dt: f32) {
        if self.plugins.host.is_none() {
            return;
        }
        self.watch_players(srv);
        self.watch_facility(srv);
        self.walk_dummies(srv, dt);
        tell!(self, srv, ServerTick { delta: dt });
        let tick = self.tick(srv);
        self.with_plugins(srv, |host, server| host.tick(tick, server));
        self.run_plugin_jobs(srv);
    }
    /// The round is over. What plugins still asked for happens before everything goes away.
    pub(crate) fn plugins_round_restarted(&mut self, srv: &mut Server) {
        tell!(self, srv, RoundRestarted {});
        self.run_plugin_jobs(srv);
    }

    /// Runs a command, which plugins can see, change, replace or answer. `run` looks for the
    /// game's own commands.
    pub(crate) fn run_command(
        &mut self,
        srv: &mut Server,
        player: Option<u32>,
        origin: CommandOrigin,
        name: &str,
        args: &[&str],
        run: impl FnOnce(&mut World, &mut Server, &str, &[&str]) -> Option<(bool, String)>,
    ) -> Option<(bool, String)> {
        let player = player.map(Player);
        let owned = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let (mut name, mut args) = (name.to_owned(), owned(args));
        if self.wants::<ev::CommandExecuting>() {
            let asked = ask!(self, srv, CommandExecuting { player, origin, name, args });
            let Some(asked) = asked else {
                return Some((false, "A plugin stopped this command.".into()));
            };
            (name, args) = (asked.name, asked.args);
        }
        let own = self.plugins_command(srv, player, origin, &name, &args);
        let result = own.or_else(|| self.plugin_command(srv, player, origin, &name, &args)).or_else(|| {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            run(self, srv, &name, &args)
        });
        let (success, response) = result?;
        let mut event = ev::CommandExecuted { player, origin, name, args, success, response };
        if self.wants::<ev::CommandExecuted>() {
            self.emit(srv, &mut event);
        }
        Some((event.success, event.response))
    }
    fn plugin_command(
        &mut self,
        srv: &mut Server,
        player: Option<Player>,
        origin: CommandOrigin,
        name: &str,
        args: &[String],
    ) -> Option<(bool, String)> {
        let client = origin == CommandOrigin::ClientConsole;
        let index = self.plugins.commands.iter().position(|c| c.matches(name, client))?;
        if let Some(needed) = self.plugins.commands[index].required_permission() {
            // Whoever is on a query connection has no group, only permissions of the game.
            let permitted = match player {
                Some(Player(id)) => self.plugin_permission(id, needed),
                None => self.sender_permissions(None) & CONSOLE_COMMANDS != 0,
            };
            if !permitted {
                return Some((false, format!("You don't have the permission {needed}.")));
            }
        }
        let call = CommandCall { player, origin, name: name.into(), args: args.to_vec() };
        let result = self.with_plugins(srv, |host, server| host.command(index, &call, server))?;
        Some(match result {
            Ok(text) => (true, text),
            Err(text) => (false, text),
        })
    }
    /// `plugins` and `plugins reload`.
    fn plugins_command(
        &mut self,
        srv: &mut Server,
        player: Option<Player>,
        origin: CommandOrigin,
        name: &str,
        args: &[String],
    ) -> Option<(bool, String)> {
        if origin == CommandOrigin::ClientConsole || !["plugins", "pl"].iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return None;
        }
        if self.sender_permissions(player.map(|p| p.0)) & CONSOLE_COMMANDS == 0 {
            return Some((false, "You don't have permissions to execute this command.\nRequired permission: ServerConsoleCommands".into()));
        }
        Some(match args.first().map(|a| a.to_ascii_lowercase()).as_deref() {
            None => (true, self.describe_plugins()),
            Some("reload") if self.plugins.host.is_some() => {
                self.reload_plugins(srv);
                (true, format!("Plugins reloaded.\n{}", self.describe_plugins()))
            }
            Some("reload") => (false, self.describe_plugins()),
            Some(_) => (false, "Usage: plugins [reload]".into()),
        })
    }
    pub(crate) fn plugin_commands(&self) -> &[Command] {
        &self.plugins.commands
    }
    /// The commands of plugins at the end of `help`.
    pub(crate) fn plugin_command_list(&self, client: bool) -> String {
        let shown = |c: &&Command| if client { c.audiences().1 } else { c.audiences().0 };
        let mut list = String::new();
        for command in self.plugins.commands.iter().filter(shown) {
            let (name, aliases, description, _) = command.describe();
            list += &format!("\n{name} - {description}");
            if !aliases.is_empty() {
                list += &format!(" - Aliases: {}", aliases.join(", "));
            }
        }
        if list.is_empty() { list } else { format!("\nCommands of plugins:{list}") }
    }
    /// `help` of a command of a plugin.
    pub(crate) fn plugin_help(&self, name: &str, client: bool) -> Option<String> {
        let (name, aliases, description, usage) = self.plugins.commands.iter().find(|c| c.matches(name, client))?.describe();
        let mut text = format!("{name} - {description}");
        if !usage.is_empty() {
            text += &format!("\nUsage: {name} {usage}");
        }
        if !aliases.is_empty() {
            text += &format!("\nAliases: {}", aliases.join(", "));
        }
        Some(text)
    }
    /// Whether `permissions.toml` allows something to a player.
    pub(crate) fn plugin_permission(&self, id: u32, permission: &str) -> bool {
        let group = self.group_name(id);
        self.plugins.permitted.as_ref().is_some_and(|p| p(group.as_deref(), permission))
    }
}
