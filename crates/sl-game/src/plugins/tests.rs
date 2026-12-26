//! The bridge, seen from a plugin.
use super::*;
use crate::{roles::RoleTypeId as Role, test_support::Lobby};
use sl_plugin::{events::{CANCELLABLE, EVENTS}, host::lend, prelude as api_types};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    io::Write,
    rc::Rc,
    sync::Mutex,
};

mod changes;
mod commands;
mod reach;
mod target;

type Rule = Box<dyn FnMut(&mut Vec<u8>)>;
/// The number of an event and its data.
type Seen = (usize, Vec<u8>);

/// A plugin that listens to everything, takes notes and does what the test wants.
#[derive(Clone, Default)]
pub(crate) struct Spy {
    seen: Rc<RefCell<Vec<Seen>>>,
    rules: Rc<RefCell<HashMap<usize, Rule>>>,
    commands: Rc<RefCell<Vec<Command>>>,
    /// The event to cancel whenever it comes.
    refused: Rc<Cell<Option<usize>>>,
}
impl Spy {
    pub fn new(l: &mut Lobby) -> Self {
        Self::with_commands(l, Vec::new())
    }
    fn with_commands(l: &mut Lobby, commands: Vec<Command>) -> Self {
        let spy = Self { commands: Rc::new(commands.into()), ..Default::default() };
        if let Ok(refused) = std::env::var("SL_REFUSE") {
            let index = EVENTS.iter().position(|e| e.1 == refused).unwrap();
            assert!(CANCELLABLE[index]);
            spy.refused.set(Some(index));
        }
        l.world.start_plugins(&mut l.server, Box::new(spy.clone()));
        spy
    }
    /// Lets every test run with a plugin that listens, if `SL_SPY` is set. Spies cancel the event
    /// `SL_REFUSE`. `tools/plugin-events.py` looks at what happens then.
    pub fn follow_test(l: &mut Lobby) {
        if std::env::var_os("SL_SPY").is_some() {
            Self::new(l);
        }
    }
    /// What to do with an event, from now on.
    pub fn on<E: Event>(&self, mut f: impl FnMut(&mut E) + 'static) {
        let rule = move |data: &mut Vec<u8>| {
            let mut event = postcard::from_bytes(data).unwrap();
            f(&mut event);
            *data = postcard::to_stdvec(&event).unwrap();
        };
        self.rules.borrow_mut().insert(E::INDEX, Box::new(rule));
    }
    /// The events of a kind since the last look, as they were when they arrived.
    pub fn took<E: Event>(&self) -> Vec<E> {
        let mut found = Vec::new();
        self.seen.borrow_mut().retain(|(index, data)| {
            if *index == E::INDEX {
                found.push(postcard::from_bytes(data).unwrap());
            }
            *index != E::INDEX
        });
        found
    }
    /// Forgets the events so far and tells their names.
    pub fn names(&self) -> Vec<&'static str> {
        let seen = self.seen.take();
        seen.iter().map(|e| EVENTS[e.0].1).filter(|n| *n != "ServerTick").collect()
    }
}
/// Writes in the file `SL_SPY` which test an event comes up in, once.
fn list(name: &'static str) {
    static SEEN: Mutex<BTreeSet<(&str, String)>> = Mutex::new(BTreeSet::new());
    let Some(path) = std::env::var_os("SL_SPY") else { return };
    let test = std::thread::current().name().unwrap_or_default().to_owned();
    if SEEN.lock().unwrap().insert((name, test.clone())) {
        let mut file = std::fs::File::options().create(true).append(true).open(path).unwrap();
        file.write_all(format!("{name} {test}\n").as_bytes()).unwrap();
    }
}
impl Host for Spy {
    fn listened(&self) -> Vec<bool> {
        vec![true; EVENTS.len()]
    }
    fn emit(&mut self, event: usize, data: &mut Vec<u8>, server: &mut dyn Caller) {
        list(EVENTS[event].1);
        self.seen.borrow_mut().push((event, data.clone()));
        if let Some(rule) = self.rules.borrow_mut().get_mut(&event) {
            lend(server, || rule(data));
        }
        if self.refused.get() == Some(event) {
            *data.last_mut().unwrap() = 0;
        }
    }
    fn tick(&mut self, _: Tick, _: &mut dyn Caller) {}
    fn commands(&self) -> Vec<Command> {
        self.commands.borrow().clone()
    }
    fn command(&mut self, index: usize, call: &CommandCall, _: &mut dyn Caller) -> Result<String, String> {
        let name = self.commands.borrow()[index].describe().0.to_owned();
        if call.args.is_empty() { Err("no arguments".into()) } else { Ok(format!("{name}: {}", call.rest(0))) }
    }
    fn permissions(&self) -> Permitted {
        Rc::new(|group, permission| group == Some("owner") || permission == "for.everybody")
    }
    fn reload(&mut self, _: Tick, _: &mut dyn Caller) {}
    fn stop(&mut self, _: &mut dyn Caller) {}
    fn describe(&self) -> String {
        "A spy.".into()
    }
}
impl Lobby {
    /// Uses the API like a plugin, changes included.
    pub fn plugin<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let result = lend(&mut Access { world: &mut self.world, srv: &mut self.server }, f);
        self.world.run_plugin_jobs(&mut self.server);
        result
    }
}

async fn lobby(count: usize) -> Lobby {
    let config = sl_config::GameConfig { spawn_protect_enabled: false, map_seed: 1, ..Default::default() };
    let mut l = Lobby::new(count, config).await;
    l.world.generate_layout(&mut l.server, 1);
    l.world.spawn_host(&mut l.server);
    l.server.begin_frame();
    l
}

/// Numbers that look like calls, from a generator that always gives the same ones.
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The server is built without unwinding, so a call that panics ends it.
#[tokio::test]
async fn no_call_breaks_the_server_whatever_its_arguments() {
    let mut l = lobby(3).await;
    let _spy = Spy::new(&mut l);
    l.world.force_round_start(&mut l.server);
    l.set_role(l.players[0], Role::Scientist);
    l.set_role(l.players[1], Role::Scp173);
    l.set_role(l.players[2], Role::Scp079);
    let mut noise = Noise(0x5c951);
    // These end the round or the server, which other tests do.
    let ends = ["round::restart", "server::shutdown", "server::restart"];
    let handles: Vec<u32> = l.plugin(|| {
        use api_types::*;
        let mut handles: Vec<u32> = Player::all().iter().map(|p| p.0).collect();
        handles.extend(map::doors().iter().take(3).map(|d| d.0));
        handles.extend(map::pickups().iter().take(3).map(|p| p.0));
        handles.extend(Player::all().iter().flat_map(|p| p.items()).map(|i| i.0));
        handles.extend([0, 1, 2, 5, u32::MAX]);
        handles
    });
    let mut understood = 0;
    for round in 0..60 {
        for (id, name) in sl_plugin::api::calls().filter(|c| !ends.contains(&c.1)) {
            let mut args = Vec::new();
            if name.contains('.') || noise.next().is_multiple_of(2) {
                args = postcard::to_stdvec(&handles[noise.next() as usize % handles.len()]).unwrap();
            }
            // Zeros and ones are the variants, lengths and booleans of small values.
            args.extend((0..64).map(|_| match round % 3 {
                0 => 0,
                1 => (noise.next() % 3) as u8,
                _ => noise.next() as u8,
            }));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut out = Vec::new();
                let known = Access { world: &mut l.world, srv: &mut l.server }.call(id, &args, &mut out);
                l.world.run_plugin_jobs(&mut l.server);
                known
            }));
            match result {
                Ok(known) => understood += u32::from(known),
                Err(_) => panic!("{name} panicked with {args:?}"),
            }
        }
        crate::Game::update(&mut l.world, &mut l.server, 0.05);
        l.server.begin_frame();
        l.drain();
    }
    assert!(understood > 10_000, "{understood}");
}
