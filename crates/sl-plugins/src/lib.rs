//! Loads the plugins, native libraries and WebAssembly, and runs their handlers.
//!
//! This is the only crate that touches foreign code, so the unsafe code of the plugin system is
//! here and in `sl_plugin::abi`.
mod http;
mod permissions;
mod wasm;

use permissions::Permissions;
use sl_plugin::abi::{self, op, status, Exports, Folders, HostRef, Info, Manifest, Sink, Tick};
use sl_plugin::api::{DEFINE_SETTINGS, LOG};
use sl_plugin::command::{Command, CommandCall};
use sl_plugin::events::EVENTS;
use sl_plugin::host::{Caller, Permitted, Plugins};
use sl_plugin::settings::Setting;
use std::cell::RefCell;
use std::ffi::c_void;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tracing::{debug, error, info, warn};
use wasm::Wasm;

/// A handler that takes longer gets a line in the log.
const SLOW: Duration = Duration::from_millis(50);

/// Where the plugins, their settings and their files are.
#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub port: u16,
}
impl Paths {
    /// The folders with libraries: for every server of this computer, then for this one.
    fn libraries(&self) -> [PathBuf; 2] {
        let plugins = self.root.join("plugins");
        [plugins.join("global"), plugins.join(self.port.to_string())]
    }
    fn configs(&self) -> PathBuf {
        self.root.join("configs").join(self.port.to_string())
    }
    fn folders(&self, plugin: &str) -> std::io::Result<Folders> {
        // Names come from Cargo.toml or the author; keep them from leaving the folder.
        let name: String = plugin.chars().map(|c| if c.is_alphanumeric() || "-_ ".contains(c) { c } else { '_' }).collect();
        let config = self.configs().join(&name);
        let data = self.root.join("data").join(self.port.to_string()).join(&name);
        std::fs::create_dir_all(&config)?;
        std::fs::create_dir_all(&data)?;
        let text = |p: PathBuf| p.to_string_lossy().into_owned();
        Ok(Folders { config: text(config), data: text(data) })
    }
}

/// The settings every plugin wants in the menu of the players. The game has one list for all.
#[derive(Clone, Default)]
struct Menus(Rc<RefCell<Vec<Menu>>>);
/// The name of a plugin and what it wants in the menu.
type Menu = (String, Vec<Setting>);
impl Menus {
    fn define(&self, plugin: &str, entries: Vec<Setting>, server: &mut dyn Caller) {
        let mut menus = self.0.borrow_mut();
        let shared = |id: i32| menus.iter().find(|m| m.0 != plugin && m.1.iter().any(|s| s.id == id));
        if let Some((entry, (other, _))) = entries.iter().find_map(|e| Some((e, shared(e.id)?))) {
            warn!("{plugin} and {other} both have a setting with the number {}.", entry.id);
        }
        match menus.iter_mut().find(|m| m.0 == plugin) {
            Some(mine) => mine.1 = entries,
            None => menus.push((plugin.into(), entries)),
        }
        let all: Vec<Setting> = menus.iter().flat_map(|m| m.1.iter().cloned()).collect();
        drop(menus);
        show_settings(&all, server);
    }
    fn clear(&self, server: &mut dyn Caller) {
        if !self.0.take().is_empty() {
            show_settings(&[], server);
        }
    }
}
fn show_settings(entries: &[Setting], server: &mut dyn Caller) {
    if let Ok(args) = postcard::to_stdvec(entries) {
        server.call(DEFINE_SETTINGS, &args, &mut Vec::new());
    }
}

/// A native library.
struct Native {
    exports: &'static Exports,
    instance: *mut c_void,
}
impl Native {
    fn new(exports: &'static Exports) -> Result<Self, String> {
        if exports.abi != abi::ABI {
            return Err("it was made for another kind of server".into());
        }
        let ([major, minor], (ours, newest)) = (exports.api, abi::API_VERSION);
        if major != ours || minor > newest {
            return Err(format!("it needs version {major}.{minor} of the plugin API and this server has {ours}.{newest}"));
        }
        // SAFETY: `create` makes an instance and has no conditions.
        Ok(Self { exports, instance: unsafe { (exports.create)() } })
    }
    fn run(&mut self, op: u32, index: u32, data: &[u8], served: Option<&mut Served>) -> Result<Vec<u8>, String> {
        let host = served.map(|s| HostRef { ctx: std::ptr::from_mut(s).cast(), call: serve });
        let host = host.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        let mut out: Vec<u8> = Vec::new();
        // SAFETY: `instance` came from this library's `create` and was not destroyed; `host`
        // is null or outlives the call; `collect` gets the Vec it expects.
        let status = unsafe {
            (self.exports.call)(self.instance, op, index, data.as_ptr(), data.len(), host, abi::collect, (&raw mut out).cast())
        };
        match status {
            status::OK => Ok(out),
            status::PANICKED => Err(format!("panicked: {}", String::from_utf8_lossy(&out))),
            _ => Err("did not understand the server".into()),
        }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: the instance came from this library's `create`, and nothing uses it anymore.
        unsafe { (self.exports.destroy)(self.instance) };
    }
}

/// What a plugin is made of.
enum Code {
    Native(Native),
    Wasm(Box<Wasm>),
}
impl Code {
    fn run(&mut self, op: u32, index: u32, data: &[u8], served: Option<&mut Served>) -> Result<Vec<u8>, String> {
        match self {
            Self::Native(native) => native.run(op, index, data, served),
            Self::Wasm(wasm) => wasm.run(op, index, data, served),
        }
    }
    /// Whether it broke in a way that nothing of it can run anymore.
    fn stopped(&self) -> bool {
        matches!(self, Self::Wasm(wasm) if wasm.stopped)
    }
}

/// A plugin that runs.
struct Loaded {
    info: Info,
    code: Code,
    manifest: Manifest,
    menus: Menus,
    /// The time its handlers took since it was loaded, without the start.
    spent: Duration,
    /// When a panic was logged last, and how many were not since.
    complained: Option<Instant>,
    silenced: u32,
}

/// The server and the plugin that talks to it.
struct Served<'a> {
    server: &'a mut dyn Caller,
    plugin: &'a str,
    menus: &'a Menus,
}
impl Served<'_> {
    /// Answers a call of the plugin. `None` if this server does not know it.
    fn answer(&mut self, id: u32, args: &[u8]) -> Option<Vec<u8>> {
        let mut answer = Vec::new();
        if id == LOG {
            if let Ok((level, text)) = postcard::from_bytes::<(u8, &str)>(args) {
                log(self.plugin, level, text);
            }
        } else if id == DEFINE_SETTINGS {
            if let Ok(entries) = postcard::from_bytes(args) {
                self.menus.define(self.plugin, entries, self.server);
            }
        } else if !self.server.call(id, args, &mut answer) {
            warn!("[{}] used something this server does not know (call {id:#x})", self.plugin);
            return None;
        }
        Some(answer)
    }
}
unsafe extern "C" fn serve(ctx: *mut c_void, id: u32, args: *const u8, len: usize, sink: Sink, out: *mut c_void) -> i32 {
    // SAFETY: `ctx` is the Served `Native::run` lends for the time of the call, and the
    // plugin calls back on the same thread.
    let served = unsafe { &mut *ctx.cast::<Served>() };
    // SAFETY: the plugin passes `len` bytes that live until this returns.
    let args = unsafe { abi::bytes(args, len) };
    let Some(answer) = served.answer(id, args) else { return status::UNKNOWN };
    if !answer.is_empty() {
        // SAFETY: the plugin gave `sink` along with `out`.
        unsafe { sink(out, answer.as_ptr(), answer.len()) };
    }
    status::OK
}
fn log(plugin: &str, level: u8, text: &str) {
    match level {
        1 => error!("[{plugin}] {text}"),
        2 => warn!("[{plugin}] {text}"),
        3 => info!("[{plugin}] {text}"),
        _ => debug!("[{plugin}] {text}"),
    }
}

impl Loaded {
    fn new(code: Code, menus: Menus) -> Result<Self, String> {
        let mut plugin = Self {
            info: Info::default(),
            code,
            manifest: Manifest::default(),
            menus,
            spent: Duration::ZERO,
            complained: None,
            silenced: 0,
        };
        let bytes = plugin.code.run(op::INFO, 0, &[], None).map_err(|_| "it does not say its name")?;
        plugin.info = postcard::from_bytes(&bytes).map_err(|e| e.to_string())?;
        Ok(plugin)
    }
    /// Runs something of the plugin, which can use the server meanwhile.
    fn call(&mut self, op: u32, index: u32, data: &[u8], server: &mut dyn Caller) -> Result<Vec<u8>, String> {
        let name = std::mem::take(&mut self.info.name);
        let menus = self.menus.clone();
        let mut served = Served { server, plugin: &name, menus: &menus };
        let start = Instant::now();
        let result = self.code.run(op, index, data, Some(&mut served));
        self.spent += start.elapsed();
        self.info.name = name;
        result
    }
    fn enable(&mut self, paths: &Paths, tick: Tick, server: &mut dyn Caller) -> Result<(), String> {
        let mut folders = paths.folders(&self.info.name).map_err(|e| e.to_string())?;
        if let Code::Wasm(wasm) = &mut self.code {
            folders = wasm.mount(&folders)?;
        }
        let data = postcard::to_stdvec(&(folders, tick)).map_err(|e| e.to_string())?;
        let answer = self.call(op::ENABLE, 0, &data, server)?;
        let result: Result<Manifest, String> = postcard::from_bytes(&answer).map_err(|e| e.to_string())?;
        self.manifest = result?;
        self.spent = Duration::ZERO;
        Ok(())
    }
    /// Logs an error, but not one per frame.
    fn complain(&mut self, place: &str, problem: &str) {
        let now = Instant::now();
        if self.complained.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1)) {
            self.silenced += 1;
            return;
        }
        let more = match std::mem::take(&mut self.silenced) {
            0 => String::new(),
            n => format!(" ({n} more errors since the last one)"),
        };
        error!("[{}] {place} {problem}{more}", self.info.name);
        self.complained = Some(now);
    }
}
/// The plugins of a server.
pub struct Loader {
    paths: Paths,
    /// Copies of the libraries that were loaded.
    copies: u32,
    plugins: Vec<Loaded>,
    /// The plugin and the handler of every listener, by event.
    listeners: Vec<Vec<(usize, u32)>>,
    /// The plugin and the index of every command.
    commands: Vec<(usize, u32)>,
    permissions: Rc<Permissions>,
    menus: Menus,
    frames: u32,
}
impl Loader {
    /// Finds the folders, without loading anything yet.
    pub fn new(paths: Paths) -> Self {
        Self {
            paths,
            copies: 0,
            plugins: Vec::new(),
            listeners: vec![Vec::new(); EVENTS.len()],
            commands: Vec::new(),
            permissions: Rc::default(),
            menus: Menus::default(),
            frames: 0,
        }
    }

    /// Loads every plugin of the folders.
    pub fn load(&mut self, tick: Tick, server: &mut dyn Caller) {
        let folders = self.paths.libraries();
        for folder in folders.iter().chain([&self.paths.configs()]) {
            if let Err(e) = std::fs::create_dir_all(folder) {
                warn!("Could not create {}: {e}", folder.display());
            }
        }
        let path = self.paths.configs().join("permissions.toml");
        self.permissions = Rc::new(Permissions::load(&path).unwrap_or_else(|e| {
            error!("{}: {e}", path.display());
            Permissions::default()
        }));
        for path in folders.iter().flat_map(|f| libraries(f)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let result = if is_wasm(&path) {
                Wasm::open(&path, &self.paths.root.join("plugins").join(".compiled"))
                    .and_then(|wasm| self.start(Code::Wasm(Box::new(wasm)), tick, server))
            } else {
                self.open(&path).and_then(|exports| self.add(exports, tick, server))
            };
            if let Err(e) = result {
                error!("Could not load the plugin {name}: {e}");
            }
        }
        if !self.plugins.is_empty() {
            info!("{} plugin(s) loaded.", self.plugins.len());
        }
    }

    /// Starts a plugin from what its library exports.
    pub fn add(&mut self, exports: &'static Exports, tick: Tick, server: &mut dyn Caller) -> Result<(), String> {
        self.start(Code::Native(Native::new(exports)?), tick, server)
    }
    fn start(&mut self, code: Code, tick: Tick, server: &mut dyn Caller) -> Result<(), String> {
        let mut plugin = Loaded::new(code, self.menus.clone())?;
        let (name, version) = (plugin.info.name.clone(), plugin.info.version.clone());
        if self.plugins.iter().any(|p| p.info.name == name) {
            return Err(format!("there already is a plugin called {name}"));
        }
        if matches!(&plugin.code, Code::Native(native) if native.exports.unwinds == 0) {
            warn!("{name} was built with panic = \"abort\", so a panic in it stops the server.");
        }
        plugin.enable(&self.paths, tick, server)?;
        let by = if plugin.info.authors.is_empty() { String::new() } else { format!(" by {}", plugin.info.authors) };
        info!("Loaded {name} {version}{by}.");
        self.plugins.push(plugin);
        self.index();
        Ok(())
    }

    /// Loads a copy, so the file can be replaced while the server runs.
    fn open(&mut self, path: &Path) -> Result<&'static Exports, String> {
        let copies = self.paths.root.join("plugins").join(".loaded");
        let mine = copies.join(format!("{}-{}", self.paths.port, std::process::id()));
        if self.copies == 0 {
            forget_old_copies(&copies, &format!("{}-", self.paths.port));
        }
        self.copies += 1;
        std::fs::create_dir_all(&mine).map_err(|e| e.to_string())?;
        let copy = mine.join(format!("{}-{}", self.copies, path.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::copy(path, &copy).map_err(|e| e.to_string())?;
        // SAFETY: loading a library runs its code. Whoever runs the server put it in the
        // folder for that, and a plugin made with the SDK has no initializers.
        let library = unsafe { libloading::Library::new(&copy) }.map_err(|e| error_text(&e))?;
        // SAFETY: the symbol is an Exports, whose first field says if the rest can be read.
        let symbol = unsafe { library.get::<*const Exports>(abi::SYMBOL) };
        let exports = symbol.map(|s| *s).map_err(|_| "it is not a plugin of this server")?;
        // The plugin can leave threads and thread-locals behind, so its code stays forever.
        std::mem::forget(library);
        // SAFETY: a static of a library that is never unloaded.
        unsafe { exports.as_ref() }.ok_or_else(|| "it is not a plugin of this server".into())
    }

    /// Looks up who listens to what, after plugins came or went.
    fn index(&mut self) {
        let mut found: Vec<Vec<(i8, usize, u32)>> = vec![Vec::new(); EVENTS.len()];
        self.commands.clear();
        for (i, plugin) in self.plugins.iter().enumerate() {
            for (handler, (id, priority)) in plugin.manifest.handlers.iter().enumerate() {
                match EVENTS.iter().position(|e| e.0 == *id) {
                    Some(event) => found[event].push((*priority, i, handler as u32)),
                    None => warn!("{} listens to an event this server does not have.", plugin.info.name),
                }
            }
            self.commands.extend((0..plugin.manifest.commands.len()).map(|c| (i, c as u32)));
        }
        let order = |mut list: Vec<(i8, usize, u32)>| {
            list.sort_by_key(|l| std::cmp::Reverse(l.0));
            list.into_iter().map(|(_, plugin, handler)| (plugin, handler)).collect()
        };
        self.listeners = found.into_iter().map(order).collect();
    }
}

fn error_text(e: &libloading::Error) -> String {
    // The outer error only names the function that failed.
    std::error::Error::source(e).map_or_else(|| e.to_string(), |s| s.to_string())
}
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}
fn is_wasm(path: &Path) -> bool {
    has_extension(path, "wasm")
}
/// The native plugins and the ones in WebAssembly.
fn libraries(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path());
    let mut found: Vec<PathBuf> =
        entries.filter(|p| is_wasm(p) || has_extension(p, std::env::consts::DLL_EXTENSION)).collect();
    found.sort();
    found
}
/// Deletes the copies servers on this port left behind.
fn forget_old_copies(folder: &Path, prefix: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            // On Windows the files of a server that still runs cannot be deleted.
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

impl Plugins for Loader {
    fn listened(&self) -> Vec<bool> {
        self.listeners.iter().map(|l| !l.is_empty()).collect()
    }
    fn emit(&mut self, event: usize, data: &mut Vec<u8>, server: &mut dyn Caller) {
        for i in 0..self.listeners[event].len() {
            let (plugin, handler) = self.listeners[event][i];
            let plugin = &mut self.plugins[plugin];
            if plugin.code.stopped() {
                continue;
            }
            let before = plugin.spent;
            match plugin.call(op::EVENT, handler, data, server) {
                Ok(changed) if changed.is_empty() => {}
                Ok(changed) => *data = changed,
                Err(e) => plugin.complain(&format!("in {}", EVENTS[event].1), &e),
            }
            let took = plugin.spent - before;
            if took > SLOW {
                warn!("[{}] took {} ms in {}.", plugin.info.name, took.as_millis(), EVENTS[event].1);
            }
        }
    }
    fn tick(&mut self, tick: Tick, server: &mut dyn Caller) {
        self.frames += 1;
        if self.plugins.is_empty() {
            return;
        }
        let Ok(data) = postcard::to_stdvec(&tick) else { return };
        for plugin in self.plugins.iter_mut().filter(|p| !p.code.stopped()) {
            let before = plugin.spent;
            if let Err(e) = plugin.call(op::TICK, 0, &data, server) {
                plugin.complain("in a timer", &e);
            }
            let took = plugin.spent - before;
            if took > SLOW {
                warn!("[{}] took {} ms in its timers.", plugin.info.name, took.as_millis());
            }
        }
    }
    fn commands(&self) -> Vec<Command> {
        self.plugins.iter().flat_map(|p| p.manifest.commands.iter().cloned()).collect()
    }
    fn command(&mut self, index: usize, call: &CommandCall, server: &mut dyn Caller) -> Result<String, String> {
        let &(plugin, command) = self.commands.get(index).ok_or("Unknown command.")?;
        let plugin = &mut self.plugins[plugin];
        let data = postcard::to_stdvec(call).map_err(|e| e.to_string())?;
        match plugin.call(op::COMMAND, command, &data, server) {
            Ok(answer) => postcard::from_bytes(&answer).map_err(|e| e.to_string())?,
            Err(e) => {
                plugin.complain(&format!("in the command {}", call.name), &e);
                // The log has the rest, like a stack trace.
                Err(format!("The command failed: {} {}", plugin.info.name, e.lines().next().unwrap_or_default()))
            }
        }
    }
    fn permissions(&self) -> Permitted {
        let permissions = self.permissions.clone();
        Rc::new(move |group, permission| permissions.allows(group, permission))
    }
    fn reload(&mut self, tick: Tick, server: &mut dyn Caller) {
        self.stop(server);
        self.load(tick, server);
    }
    fn stop(&mut self, server: &mut dyn Caller) {
        // The last one may build on the first.
        while let Some(mut plugin) = self.plugins.pop() {
            if plugin.code.stopped() {
                continue;
            }
            if let Err(e) = plugin.call(op::DISABLE, 0, &[], server) {
                plugin.complain("while stopping", &e);
            }
        }
        self.menus.clear(server);
        self.index();
        self.frames = 0;
    }
    fn describe(&self) -> String {
        if self.plugins.is_empty() {
            return "No plugins are loaded.".into();
        }
        let mut text = format!("{} plugin(s):", self.plugins.len());
        for Loaded { info, manifest, spent, code, .. } in &self.plugins {
            let per_frame = spent.as_secs_f64() * 1e6 / f64::from(self.frames.max(1));
            let _ = write!(text, "\n- {} {}", info.name, info.version);
            if !info.authors.is_empty() {
                let _ = write!(text, " by {}", info.authors);
            }
            if !info.description.is_empty() {
                let _ = write!(text, ": {}", info.description);
            }
            let _ = write!(
                text,
                "\n  {} handlers, {} commands, {per_frame:.1} \u{b5}s per frame",
                manifest.handlers.len(),
                manifest.commands.len(),
            );
            if let Code::Wasm(wasm) = code {
                let _ = write!(text, ", {} MB of memory", wasm.memory() >> 20);
            }
            if code.stopped() {
                text += "\n  It broke and does not run anymore. `plugins reload` starts it again.";
            }
        }
        text
    }
}
