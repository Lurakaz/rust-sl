//! Runs a plugin on behalf of the server.
use crate::abi::{self, op, status, Exports, HostRef, Info, Manifest, Sink, Tick};
use crate::command::{Command, CommandCall};
use crate::events::Event;
use crate::task::{Done, CURRENT};
use crate::{timer, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

/// A plugin. [`export_plugin!`](crate::export_plugin) makes it the one of the library.
pub trait Plugin: Sized + 'static {
    /// The settings in `config.toml`, which is written with the defaults if there is none.
    /// `()` needs no file.
    type Config: Serialize + DeserializeOwned + Default;

    /// Starts the plugin and says what it listens to. An error keeps it from loading.
    fn enable(config: Self::Config, hooks: &mut Hooks<Self>) -> Result<Self>;

    /// The server stops or reloads its plugins.
    fn disable(&mut self) {}
}

/// Who gets an event first. Handlers with the same priority run in the order of the plugins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i8)]
pub enum Priority {
    /// Sees what everybody else changed and has the last word.
    Lowest = -2,
    Low = -1,
    #[default]
    Normal = 0,
    High = 1,
    Highest = 2,
}

type Handler<P> = Box<dyn FnMut(&mut P, &[u8], &mut Vec<u8>) -> postcard::Result<()>>;
type CommandHandler<P> = Box<dyn FnMut(&mut P, &CommandCall) -> Result<String>>;

/// Collects the events and commands of a plugin while it starts.
pub struct Hooks<P> {
    manifest: Manifest,
    handlers: Vec<Handler<P>>,
    commands: Vec<CommandHandler<P>>,
}
impl<P: Plugin> Hooks<P> {
    /// Runs `f` whenever the event of its argument happens.
    pub fn on<E: Event>(&mut self, f: impl FnMut(&mut P, &mut E) + 'static) {
        self.on_with(Priority::Normal, f);
    }
    pub fn on_with<E: Event>(&mut self, priority: Priority, mut f: impl FnMut(&mut P, &mut E) + 'static) {
        self.manifest.handlers.push((E::ID, priority as i8));
        self.handlers.push(Box::new(move |plugin, data, out| {
            let mut event: E = postcard::from_bytes(data)?;
            f(plugin, &mut event);
            if E::MUTABLE {
                *out = postcard::to_extend(&event, std::mem::take(out))?;
            }
            Ok(())
        }));
    }
    /// Adds a command. The answer goes to whoever used it; an error shows in red.
    pub fn command(&mut self, command: Command, f: impl FnMut(&mut P, &CommandCall) -> Result<String> + 'static) {
        self.manifest.commands.push(command);
        self.commands.push(Box::new(f));
    }
}

struct Running {
    id: u64,
    due: f64,
    round: Option<u32>,
    every: Option<f64>,
    run: crate::timer::Run,
}

struct Runtime<P> {
    info: Info,
    plugin: Option<P>,
    hooks: Hooks<P>,
    timers: Vec<Running>,
    tick: Tick,
    back: (Sender<Done>, Receiver<Done>),
}

/// What the server holds, without the type of the plugin.
trait Run {
    fn run(&mut self, op: u32, index: u32, data: &[u8], out: &mut Vec<u8>) -> postcard::Result<bool>;
}

thread_local! {
    static FOLDERS: RefCell<abi::Folders> = RefCell::default();
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}
/// The folder of the plugin's `config.toml`.
pub fn config_dir() -> PathBuf {
    FOLDERS.with_borrow(|f| PathBuf::from(&f.config))
}
/// A folder for the files of the plugin. It exists already.
pub fn data_dir() -> PathBuf {
    FOLDERS.with_borrow(|f| PathBuf::from(&f.data))
}

impl<P: Plugin> Runtime<P> {
    /// Adds and removes the timers the last function asked for.
    fn collect_timers(&mut self) {
        let Tick { now, round } = self.tick;
        self.timers.extend(timer::take_new().into_iter().map(|e| Running {
            id: e.id,
            due: now + e.delay,
            round: e.this_round.then_some(round),
            every: e.every,
            run: e.run,
        }));
        let cancelled = timer::take_cancelled();
        if !cancelled.is_empty() {
            self.timers.retain(|t| !cancelled.contains(&t.id));
        }
    }
    fn enable(&mut self) -> Result<Manifest> {
        self.hooks = Hooks { manifest: Manifest::default(), handlers: Vec::new(), commands: Vec::new() };
        let config = load_config(&config_dir())?;
        self.plugin = Some(P::enable(config, &mut self.hooks)?);
        Ok(std::mem::take(&mut self.hooks.manifest))
    }
    fn tick(&mut self, tick: Tick) {
        let new_round = tick.round != self.tick.round;
        self.tick = tick;
        crate::log::flush();
        if new_round {
            self.timers.retain(|t| t.round.is_none_or(|r| r == tick.round));
        }
        while let Ok(done) = self.back.1.try_recv() {
            if let Some(plugin) = &mut self.plugin {
                done(plugin);
            }
            self.collect_timers();
        }
        // The ones that start or are cancelled on the way must not move the others.
        let due: Vec<u64> = self.timers.iter().filter(|t| t.due <= tick.now).map(|t| t.id).collect();
        for id in due {
            let Some(index) = self.timers.iter().position(|t| t.id == id) else { continue };
            let mut timer = self.timers.remove(index);
            let again = timer.every.map(|every| timer.due.max(tick.now - every) + every);
            // Goes back first, so it outlives a panic and can cancel itself.
            if let Some(due) = again {
                timer.due = due;
            }
            let mut run = std::mem::replace(&mut timer.run, Box::new(|_| ()));
            if again.is_some() {
                self.timers.insert(index, timer);
            }
            let result = self.plugin.as_mut().map(|plugin| catch_unwind(AssertUnwindSafe(|| run(plugin))));
            if let Some(timer) = self.timers.iter_mut().find(|t| t.id == id) {
                timer.run = run;
            }
            self.collect_timers();
            if let Some(Err(_)) = result {
                crate::log::write(crate::log::Level::Error, format!("a timer panicked: {}", PANIC.take()));
            }
        }
    }
}
impl<P: Plugin> Run for Runtime<P> {
    fn run(&mut self, op: u32, index: u32, data: &[u8], out: &mut Vec<u8>) -> postcard::Result<bool> {
        let answer = |out: &mut Vec<u8>, bytes: postcard::Result<Vec<u8>>| bytes.map(|b| out.extend(b));
        CURRENT.set(Some(self.back.0.clone()));
        match op {
            op::INFO => answer(out, postcard::to_stdvec(&self.info))?,
            op::ENABLE => {
                let (folders, tick) = postcard::from_bytes(data)?;
                FOLDERS.set(folders);
                self.tick = tick;
                let result = self.enable().map_err(|e| e.to_string());
                answer(out, postcard::to_stdvec(&result))?;
            }
            op::EVENT => {
                let (Some(plugin), Some(handler)) = (&mut self.plugin, self.hooks.handlers.get_mut(index as usize)) else {
                    return Ok(false);
                };
                handler(plugin, data, out)?;
            }
            op::COMMAND => {
                let (Some(plugin), Some(handler)) = (&mut self.plugin, self.hooks.commands.get_mut(index as usize)) else {
                    return Ok(false);
                };
                let call = postcard::from_bytes(data)?;
                let result = handler(plugin, &call).map_err(|e| e.to_string());
                answer(out, postcard::to_stdvec(&result))?;
            }
            op::TICK => self.tick(postcard::from_bytes(data)?),
            op::DISABLE => {
                if let Some(mut plugin) = self.plugin.take() {
                    plugin.disable();
                }
                self.timers.clear();
                crate::log::flush();
            }
            _ => return Ok(false),
        }
        self.collect_timers();
        Ok(true)
    }
}

/// Reads `config.toml`. Keys it lacks keep their defaults, and a missing file is written.
fn load_config<C: Serialize + DeserializeOwned + Default>(dir: &Path) -> Result<C> {
    let defaults = C::default();
    // `()` and other types without fields have nothing to set.
    let Ok(toml::Value::Table(mut table)) = toml::Value::try_from(&defaults) else {
        return Ok(defaults);
    };
    let path = dir.join("config.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let given: toml::Table = text.parse().map_err(|e| format!("{}: {e}", path.display()))?;
            merge(&mut table, given);
            table.try_into().map_err(|e| format!("{}: {e}", path.display()).into())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(dir)?;
            std::fs::write(&path, toml::to_string_pretty(&table)?)?;
            Ok(defaults)
        }
        Err(e) => Err(format!("{}: {e}", path.display()).into()),
    }
}
fn merge(into: &mut toml::Table, from: toml::Table) {
    for (key, value) in from {
        match (into.get_mut(&key), value) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
            (_, value) => {
                into.insert(key, value);
            }
        }
    }
}

type Instance = Box<dyn Run>;

impl abi::Lent {
    fn from_raw(host: *const HostRef) -> Option<Self> {
        // SAFETY: the server passes null or a HostRef that lives as long as the call.
        unsafe { host.as_ref() }.map(|h| Self::new(*h))
    }
}

#[doc(hidden)]
pub const fn exports<P: Plugin>(unwinds: bool, create: extern "C" fn() -> *mut c_void) -> Exports {
    Exports {
        abi: abi::ABI,
        api: [abi::API_VERSION.0, abi::API_VERSION.1],
        unwinds: unwinds as u32,
        create,
        call,
        destroy,
    }
}
#[doc(hidden)]
pub fn instance<P: Plugin>(name: &str, version: &str, authors: &str, description: &str) -> *mut c_void {
    // The server logs panics with the name of the plugin; the default hook would print them
    // to its console once more.
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
        let text = info.payload().downcast_ref::<&str>().map(|s| s.to_string());
        let text = text.or_else(|| info.payload().downcast_ref::<String>().cloned());
        let text = text.unwrap_or_else(|| "panic".into()) + &place;
        if abi::on_server_thread() {
            PANIC.set(text);
        } else {
            crate::log::write(crate::log::Level::Error, format!("a thread panicked: {text}"));
        }
    }));
    let runtime = Runtime::<P> {
        info: Info {
            name: name.into(),
            version: version.into(),
            authors: authors.into(),
            description: description.into(),
        },
        plugin: None,
        hooks: Hooks { manifest: Manifest::default(), handlers: Vec::new(), commands: Vec::new() },
        timers: Vec::new(),
        tick: Tick::default(),
        back: channel(),
    };
    let instance: Instance = Box::new(runtime);
    Box::into_raw(Box::new(instance)).cast()
}
unsafe extern "C" fn call(
    plugin: *mut c_void,
    op: u32,
    index: u32,
    data: *const u8,
    len: usize,
    host: *const HostRef,
    sink: Sink,
    out: *mut c_void,
) -> i32 {
    // SAFETY: the server passes what `create` returned, to one call at a time.
    let instance = unsafe { &mut *plugin.cast::<Instance>() };
    // SAFETY: `data` holds `len` bytes during the call.
    let data = unsafe { abi::bytes(data, len) };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _host = abi::Lent::from_raw(host);
        let mut answer = Vec::new();
        instance.run(op, index, data, &mut answer).map(|known| (known, answer))
    }));
    let (status, bytes) = match result {
        Ok(Ok((true, answer))) => (status::OK, answer),
        Ok(_) => (status::UNKNOWN, Vec::new()),
        Err(payload) => {
            // Its destructor could panic again, outside of the catch.
            std::mem::forget(payload);
            (status::PANICKED, PANIC.take().into_bytes())
        }
    };
    if !bytes.is_empty() {
        // SAFETY: the server gave `sink` along with `out`.
        unsafe { sink(out, bytes.as_ptr(), bytes.len()) };
    }
    status
}
unsafe extern "C" fn destroy(plugin: *mut c_void) {
    // SAFETY: the server passes what `create` returned, once and last.
    let instance = unsafe { Box::from_raw(plugin.cast::<Instance>()) };
    if catch_unwind(AssertUnwindSafe(|| drop(instance))).is_err() {
        PANIC.take();
    }
}

#[test]
fn a_config_keeps_defaults_for_missing_keys() {
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Config {
        text: String,
        inner: Inner,
        list: Vec<crate::types::RoleTypeId>,
    }
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Inner {
        a: i32,
        b: f32,
    }
    impl Default for Config {
        fn default() -> Self {
            Self { text: "hi".into(), inner: Inner { a: 1, b: 2.5 }, list: vec![crate::types::RoleTypeId::ClassD] }
        }
    }
    let dir = std::env::temp_dir().join(format!("sl-plugin-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(load_config::<Config>(&dir).unwrap(), Config::default());
    let written = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(written.contains("text = \"hi\"") && written.contains("ClassD"), "{written}");
    assert_eq!(load_config::<Config>(&dir).unwrap(), Config::default());

    std::fs::write(dir.join("config.toml"), "[inner]\na = 7\n").unwrap();
    let read = load_config::<Config>(&dir).unwrap();
    assert_eq!((read.inner.a, read.inner.b, read.text.as_str()), (7, 2.5, "hi"));
    std::fs::write(dir.join("config.toml"), "text = 5\n").unwrap();
    let error = load_config::<Config>(&dir).unwrap_err().to_string();
    assert!(error.contains("config.toml"), "{error}");
    load_config::<()>(&dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
