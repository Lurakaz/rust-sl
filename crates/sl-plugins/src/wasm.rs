//! Plugins in WebAssembly, which can be written in C# and other languages.
//!
//! They exchange the same bytes with the server as native plugins, through the two functions of
//! `sdk/plugin.wit`. Unlike those they only reach what they are given: the server, a clock,
//! their two folders and web requests.
use crate::http::{self, Requests};
use crate::{Folders, Served};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sl_plugin::abi::{self, op};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use tracing::warn;
use wasmtime::component::{Component, Linker, Resource, ResourceTable, TypedFunc};
use wasmtime::{Config, Engine, ResourceLimiter, Store, StoreContextMut};
use wasmtime_wasi::filesystem::{Descriptor, WasiFilesystemView};
use wasmtime_wasi::p2::bindings::sync::filesystem::types::{
    DescriptorStat, ErrorCode, HostDescriptor, MetadataHashValue, PathFlags,
};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

/// The memory one plugin can have.
const MEMORY: usize = 512 << 20;
/// How often the clock ticks that stops plugins which hang.
const EPOCH: Duration = Duration::from_millis(100);
/// How many of these ticks a plugin gets for one call, and to start.
const PATIENCE: (u64, u64) = if cfg!(test) { (3, 50) } else { (50, 300) };
/// The WASI interface for files, as `wasmtime_wasi` calls it.
const FILES: &str = "wasi:filesystem/types@0.2.12";
/// Asks for the settings file. The arguments are the defaults, which are written if there is
/// none, and the answer is `Result<Vec<Entry>, String>` with what the file says.
const LOAD_CONFIG: u32 = abi::id("loader::load_config(Vec<Entry>,)Result<Vec<Entry>,String>");

/// A value of a settings file.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    List(Vec<Value>),
    Table(Vec<Entry>),
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    key: String,
    /// Goes above the key in the file.
    comment: Option<String>,
    value: Value,
}

struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    memory: usize,
    config: PathBuf,
    requests: Requests,
    lent: Lent,
}
/// The server during a call, null otherwise.
struct Lent(*mut Served<'static>);
// SAFETY: a store never leaves the thread of the loader, which is not Send. WASI only asks for
// this because it also has an asynchronous mode.
unsafe impl Send for Lent {}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}
impl ResourceLimiter for State {
    fn memory_growing(&mut self, _: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        let fits = desired <= MEMORY;
        if fits {
            self.memory = desired;
        }
        Ok(fits)
    }
    fn table_growing(&mut self, _: usize, desired: usize, _: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= 1 << 20)
    }
}

type Run = TypedFunc<(u32, u32, Vec<u8>), (Result<Vec<u8>, String>,)>;

pub(crate) struct Wasm {
    component: Component,
    store: Store<State>,
    run: Run,
    /// Whether it hung or crashed. It cannot run anymore then.
    pub stopped: bool,
}
impl Wasm {
    /// Compiles a plugin, or takes what was compiled before from the `cache` folder.
    pub fn open(path: &Path, cache: &Path) -> Result<Self, String> {
        let component = component(engine()?, path, cache).map_err(|e| format!("{e:#}"))?;
        let (store, run) = start(&component, None).map_err(|e| format!("{e:#}"))?;
        Ok(Self { component, store, run, stopped: false })
    }
    /// Starts it again with its folders, and says what they are called inside.
    pub fn mount(&mut self, folders: &Folders) -> Result<Folders, String> {
        (self.store, self.run) = start(&self.component, Some(folders)).map_err(|e| format!("{e:#}"))?;
        Ok(Folders { config: "/config".into(), data: "/data".into() })
    }
    pub fn memory(&self) -> usize {
        self.store.data().memory
    }
    pub fn run(&mut self, op: u32, index: u32, data: &[u8], served: Option<&mut Served>) -> Result<Vec<u8>, String> {
        if self.stopped {
            return Err("does not run anymore".into());
        }
        let patience = if op == op::ENABLE { PATIENCE.1 } else { PATIENCE.0 };
        self.store.set_epoch_deadline(patience);
        let served: *mut Served = served.map_or(std::ptr::null_mut(), |s| s);
        self.store.data_mut().lent = Lent(served.cast());
        let result = outside_tokio(|| self.run.call(&mut self.store, (op, index, data.to_vec())));
        self.store.data_mut().lent = Lent(std::ptr::null_mut());
        match result {
            Ok((Ok(answer),)) => Ok(answer),
            Ok((Err(problem),)) => Err(format!("failed: {problem}")),
            Err(e) => {
                self.stopped = true;
                let reason = match e.downcast_ref::<wasmtime::Trap>() {
                    Some(wasmtime::Trap::Interrupt) => format!("took more than {:?}", EPOCH * patience as u32),
                    Some(trap) => format!("crashed ({trap})"),
                    None => format!("crashed ({})", e.root_cause()),
                };
                Err(format!("{reason} and was stopped. `plugins reload` starts it again"))
            }
        }
    }
}

/// WASI waits for files with a runtime of its own, which is not possible inside of the server's.
fn outside_tokio<T>(f: impl FnOnce() -> T) -> T {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => tokio::task::block_in_place(f),
        _ => f(),
    }
}

/// The compiler and the clock, which all plugins share.
fn engine() -> Result<&'static Engine, String> {
    static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
    let engine = ENGINE.get_or_init(|| {
        let engine = Engine::new(Config::new().epoch_interruption(true)).map_err(|e| e.to_string())?;
        let clock = engine.clone();
        std::thread::Builder::new()
            .name("plugin clock".into())
            .spawn(move || loop {
                std::thread::sleep(EPOCH);
                clock.increment_epoch();
            })
            .map_err(|e| e.to_string())?;
        Ok(engine)
    });
    engine.as_ref().map_err(Clone::clone)
}

fn component(engine: &Engine, path: &Path, cache: &Path) -> wasmtime::Result<Component> {
    let bytes = std::fs::read(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let hash: String = Sha256::digest(&bytes).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let compiled = cache.join(format!("{name}-{hash}"));
    if let Ok(code) = std::fs::read(&compiled) {
        // SAFETY: only this function writes there, next to the native plugins the server runs
        // without any check. Code of another version of the compiler is an error.
        if let Ok(component) = unsafe { Component::deserialize(engine, code) } {
            return Ok(component);
        }
    }
    let component = Component::new(engine, &bytes)?;
    // The next start is faster with it, and works without it.
    let save = || -> wasmtime::Result<()> {
        std::fs::create_dir_all(cache)?;
        for old in std::fs::read_dir(cache)?.flatten() {
            if old.file_name().to_string_lossy().starts_with(&format!("{name}-")) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        // Other servers of this computer may read it at the same time.
        let new = cache.join(format!("{hash}.{}", std::process::id()));
        std::fs::write(&new, component.serialize()?)?;
        Ok(std::fs::rename(new, &compiled)?)
    };
    if let Err(e) = save() {
        warn!("Could not keep the compiled plugin {name}: {e:#}");
    }
    Ok(component)
}

/// Lists of files start with "." and "..", and .NET asks about both to leave out what is a folder.
/// Above the folders of a plugin is nothing it may see, so it took ".." for a file.
fn show_parents(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    type Args = (Resource<Descriptor>, PathFlags, String);
    let known = |path: String| if path == ".." { ".".into() } else { path };
    linker.allow_shadowing(true);
    let mut files = linker.instance(FILES)?;
    files.func_wrap("[method]descriptor.stat-at", move |mut store: StoreContextMut<State>, (folder, flags, path): Args| {
        let result: Result<DescriptorStat, ErrorCode> = match store.data_mut().filesystem().stat_at(folder, flags, known(path)) {
            Ok(stat) => Ok(stat),
            Err(e) => Err(e.downcast()?.into()),
        };
        Ok((result,))
    })?;
    files.func_wrap("[method]descriptor.metadata-hash-at", move |mut store: StoreContextMut<State>, (folder, flags, path): Args| {
        let result: Result<MetadataHashValue, ErrorCode> =
            match store.data_mut().filesystem().metadata_hash_at(folder, flags, known(path)) {
                Ok(hash) => Ok(hash),
                Err(e) => Err(e.downcast()?.into()),
            };
        Ok((result,))
    })?;
    linker.allow_shadowing(false);
    Ok(())
}

fn start(component: &Component, folders: Option<&Folders>) -> wasmtime::Result<(Store<State>, Run)> {
    let engine = component.engine();
    let mut linker = Linker::<State>::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    show_parents(&mut linker)?;
    linker.root().func_wrap("request", |mut store: StoreContextMut<State>, (id, args): (u32, Vec<u8>)| {
        let state = store.data_mut();
        if id == LOAD_CONFIG {
            let result = load_config(&state.config, &args);
            return Ok((Some(postcard::to_stdvec(&result)?),));
        }
        if id == http::SEND {
            let number = state.requests.send(postcard::from_bytes(&args)?);
            return Ok((Some(postcard::to_stdvec(&number)?),));
        }
        if id == http::DONE {
            return Ok((Some(postcard::to_stdvec(&state.requests.done())?),));
        }
        // SAFETY: `Wasm::run` puts a borrowed Served there for the time of the call and takes it
        // away afterwards, and plugins only run inside of that call.
        let served = unsafe { state.lent.0.as_mut() };
        Ok((served.and_then(|s| s.answer(id, &args)),))
    })?;
    let mut wasi = WasiCtx::builder();
    // The usual blocks of the .NET collector take 48 MB before the plugin does anything.
    wasi.inherit_stdout().inherit_stderr().env("DOTNET_GCSegmentSize", "400000");
    if let Some(folders) = folders {
        wasi.preopened_dir(&folders.config, "/config", FsPerms::ReadWrite)?;
        wasi.preopened_dir(&folders.data, "/data", FsPerms::ReadWrite)?;
    }
    let state = State {
        wasi: wasi.build(),
        table: ResourceTable::new(),
        memory: 0,
        config: folders.map(|f| Path::new(&f.config).join("config.toml")).unwrap_or_default(),
        requests: Requests::default(),
        lent: Lent(std::ptr::null_mut()),
    };
    let mut store = Store::new(engine, state);
    store.limiter(|s| s);
    store.set_epoch_deadline(PATIENCE.1);
    let run = outside_tokio(|| -> wasmtime::Result<Run> {
        linker.instantiate(&mut store, component)?.get_typed_func(&mut store, "run")
    })?;
    Ok((store, run))
}

fn load_config(path: &Path, defaults: &[u8]) -> Result<Vec<Entry>, String> {
    let problem = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(entries(text.parse().map_err(|e: toml::de::Error| problem(&e))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let defaults: Vec<Entry> = postcard::from_bytes(defaults).map_err(|e| problem(&e))?;
            let mut text = String::new();
            write_table(&mut text, "", defaults);
            std::fs::write(path, text).map_err(|e| problem(&e))?;
            Ok(Vec::new())
        }
        Err(e) => Err(problem(&e)),
    }
}
fn entries(table: toml::Table) -> Vec<Entry> {
    fn value(v: toml::Value) -> Value {
        match v {
            toml::Value::Boolean(v) => Value::Bool(v),
            toml::Value::Integer(v) => Value::Int(v),
            toml::Value::Float(v) => Value::Float(v),
            toml::Value::String(v) => Value::Text(v),
            toml::Value::Datetime(v) => Value::Text(v.to_string()),
            toml::Value::Array(v) => Value::List(v.into_iter().map(value).collect()),
            toml::Value::Table(v) => Value::Table(entries(v)),
        }
    }
    table.into_iter().map(|(key, v)| Entry { key, comment: None, value: value(v) }).collect()
}
fn to_toml(value: Value) -> toml::Value {
    match value {
        Value::Bool(v) => v.into(),
        Value::Int(v) => v.into(),
        Value::Float(v) => v.into(),
        Value::Text(v) => v.into(),
        Value::List(v) => toml::Value::Array(v.into_iter().map(to_toml).collect()),
        Value::Table(v) => toml::Value::Table(v.into_iter().map(|e| (e.key, to_toml(e.value))).collect()),
    }
}
/// Writes the values of a table and then the tables in it, with their comments.
fn write_table(out: &mut String, path: &str, table: Vec<Entry>) {
    let bare = |key: &str| !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    let name = |key: String| if bare(&key) { key } else { toml::Value::String(key).to_string() };
    let comment = |out: &mut String, text: Option<String>| {
        for line in text.iter().flat_map(|t| t.lines()) {
            *out += &format!("# {line}\n");
        }
    };
    let (tables, values): (Vec<Entry>, Vec<Entry>) =
        table.into_iter().partition(|e| matches!(&e.value, Value::Table(t) if !t.is_empty()));
    for entry in values {
        comment(out, entry.comment);
        *out += &format!("{} = {}\n", name(entry.key), to_toml(entry.value));
    }
    for entry in tables {
        let path = if path.is_empty() { name(entry.key) } else { format!("{path}.{}", name(entry.key)) };
        if !out.is_empty() {
            out.push('\n');
        }
        comment(out, entry.comment);
        *out += &format!("[{path}]\n");
        if let Value::Table(inner) = entry.value {
            write_table(out, &path, inner);
        }
    }
}

#[test]
fn settings_files_keep_values_and_comments() {
    let entry = |key: &str, comment: Option<&str>, value| Entry { key: key.into(), comment: comment.map(Into::into), value };
    let text = |t: &str| Value::Text(t.into());
    let settings = || {
        vec![
            entry("rewards", Some("By role."), Value::Table(vec![
                entry("Scp 173", None, Value::Int(5)),
                entry("deep", None, Value::Table(vec![entry("on", None, Value::Bool(true))])),
            ])),
            entry("greeting", Some("Shown to everybody.\nCan have \"colours\"."), text("a \"b\"\nc # d")),
            entry("delay", None, Value::Float(3.)),
            entry("empty", None, Value::Table(vec![])),
            entry("list", None, Value::List(vec![text("x"), text("y")])),
            entry("people", None, Value::List(vec![Value::Table(vec![entry("name", None, text("z"))])])),
        ]
    };
    let path = std::env::temp_dir().join(format!("sl-plugins-config-{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let defaults = postcard::to_stdvec(&settings()).unwrap();
    assert_eq!(load_config(&path, &defaults), Ok(vec![]));
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.starts_with("# Shown to everybody.\n# Can have \"colours\".\ngreeting = "), "{written}");
    assert!(written.contains("\n# By role.\n[rewards]\n\"Scp 173\" = 5\n\n[rewards.deep]\non = true\n"), "{written}");
    let read = load_config(&path, &defaults).unwrap();
    assert_eq!(to_toml(Value::Table(read)), to_toml(Value::Table(settings())));
    std::fs::write(&path, "greeting = ").unwrap();
    assert!(load_config(&path, &defaults).unwrap_err().contains("config-"));
    std::fs::remove_file(&path).unwrap();
}

#[cfg(test)]
mod tests {
    use super::Wasm;
    use crate::{Loader, Paths};
    use sl_plugin::abi::{id, Info, Manifest, Tick};
    use sl_plugin::command::{Command, CommandCall};
    use sl_plugin::events::{Event, *};
    use sl_plugin::host::{Caller, Plugins};
    use sl_plugin::prelude::*;

    /// A plugin that cancels `PlayerHurting`, fails in `PlayerJoined`, hangs in `PlayerLeft` and
    /// has a command that says the name of the server.
    fn plugin(name: &str) -> String {
        let info = Info { name: name.into(), version: "1".into(), ..Info::default() };
        let handlers = vec![(PlayerHurting::ID, 0), (PlayerJoined::ID, 0), (PlayerLeft::ID, 0)];
        let manifest = Manifest { handlers, commands: vec![Command::new("name")] };
        let data = [postcard::to_stdvec(&info).unwrap(), postcard::to_stdvec(&Ok::<_, String>(manifest)).unwrap()];
        let text = data.each_ref().map(|d| d.iter().map(|b| format!("\\{b:02x}")).collect::<String>());
        format!(
            r#"(component
  (import "request" (func $request (param "id" u32) (param "args" (list u8)) (result (option (list u8)))))
  (core module $memory
    (memory (export "memory") 16)
    (global $next (mut i32) (i32.const 65536))
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (local $at i32)
      (local.set $at (i32.and (i32.add (global.get $next) (i32.const 7)) (i32.const -8)))
      (global.set $next (i32.add (local.get $at) (local.get 3)))
      (local.get $at)))
  (core instance $m (instantiate $memory))
  (core func $lowered (canon lower (func $request) (memory (core memory $m "memory")) (realloc (core func $m "realloc"))))
  (core module $main
    (import "m" "memory" (memory 16))
    (import "m" "request" (func $request (param i32 i32 i32 i32)))
    (data (i32.const 1024) "{info}")
    (data (i32.const 2048) "{manifest}")
    (data (i32.const 3072) "oops")
    (func $answer (param $kind i32) (param $at i32) (param $size i32) (result i32)
      (i32.store (i32.const 16) (local.get $kind))
      (i32.store (i32.const 20) (local.get $at))
      (i32.store (i32.const 24) (local.get $size))
      (i32.const 16))
    (func (export "run") (param $op i32) (param $index i32) (param $at i32) (param $size i32) (result i32)
      (if (i32.eq (local.get $op) (i32.const 0))
        (then (return (call $answer (i32.const 0) (i32.const 1024) (i32.const {info_size})))))
      (if (i32.eq (local.get $op) (i32.const 1))
        (then (return (call $answer (i32.const 0) (i32.const 2048) (i32.const {manifest_size})))))
      (if (i32.eq (local.get $op) (i32.const 2)) (then
        (if (i32.eq (local.get $index) (i32.const 1))
          (then (return (call $answer (i32.const 1) (i32.const 3072) (i32.const 4)))))
        (if (i32.eq (local.get $index) (i32.const 2)) (then (loop $forever (br $forever))))
        ;; The last byte says whether it is allowed.
        (i32.store8 (i32.sub (i32.add (local.get $at) (local.get $size)) (i32.const 1)) (i32.const 0))
        (return (call $answer (i32.const 0) (local.get $at) (local.get $size)))))
      (if (i32.eq (local.get $op) (i32.const 3)) (then
        (call $request (i32.const {call}) (i32.const 0) (i32.const 0) (i32.const 32))
        (memory.copy (i32.const 4097) (i32.load (i32.const 36)) (i32.load (i32.const 40)))
        (return (call $answer (i32.const 0) (i32.const 4096) (i32.add (i32.load (i32.const 40)) (i32.const 1))))))
      (call $answer (i32.const 0) (i32.const 0) (i32.const 0))))
  (core instance $i (instantiate $main (with "m" (instance
    (export "memory" (memory $m "memory")) (export "request" (func $lowered))))))
  (func (export "run") (param "op" u32) (param "index" u32) (param "data" (list u8))
    (result (result (list u8) (error string)))
    (canon lift (core func $i "run") (memory (core memory $m "memory")) (realloc (core func $m "realloc")))))"#,
            info = text[0],
            manifest = text[1],
            info_size = data[0].len(),
            manifest_size = data[1].len(),
            call = id("server::name()String") as i32,
        )
    }
    struct Named;
    impl Caller for Named {
        fn call(&mut self, call: u32, _: &[u8], out: &mut Vec<u8>) -> bool {
            assert_eq!(call, id("server::name()String"));
            out.extend(postcard::to_stdvec("My server").unwrap());
            true
        }
    }

    #[test]
    fn the_interface_for_files_is_the_one_that_is_changed() {
        let mut linker = super::Linker::<super::State>::new(super::engine().unwrap());
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).unwrap();
        // Another version would be a second interface, which nobody uses.
        let mut files = linker.instance(super::FILES).unwrap();
        for call in ["stat-at", "metadata-hash-at"] {
            assert!(files.func_wrap(&format!("[method]descriptor.{call}"), |_, (): ()| Ok(())).is_err());
        }
    }

    #[test]
    fn a_plugin_in_webassembly_runs_fails_and_hangs() {
        let root = std::env::temp_dir().join(format!("sl-plugins-wasm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("plugins/global");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("one.wasm"), plugin("one")).unwrap();
        std::fs::write(folder.join("broken.wasm"), "(component").unwrap();
        let first = Wasm::open(&folder.join("one.wasm"), &root.join("plugins/.compiled"));
        assert_eq!(first.err(), None);
        let (mut loader, mut server) = (Loader::new(Paths { root: root.clone(), port: 1 }), Named);
        loader.load(Tick::default(), &mut server);
        assert!(loader.describe().starts_with("1 plugin(s):\n- one 1\n"), "{}", loader.describe());
        assert!(root.join("data/1/one").is_dir());
        let compiled = || -> Vec<_> {
            root.join("plugins/.compiled").read_dir().unwrap().map(|e| e.unwrap().file_name()).collect()
        };
        let first = compiled();
        assert_eq!(first.len(), 1);

        let mut emit = |loader: &mut Loader, event: usize, data: Vec<u8>| {
            let mut changed = data.clone();
            loader.emit(event, &mut changed, &mut server);
            (changed != data, changed)
        };
        let hurting = PlayerHurting { player: Player(1), attacker: None, damage: Damage::default(), allowed: true };
        let hurting = postcard::to_stdvec(&hurting).unwrap();
        type Emit<'a> = dyn FnMut(&mut Loader, usize, Vec<u8>) -> (bool, Vec<u8>) + 'a;
        let hurt = |loader: &mut Loader, emit: &mut Emit| {
            let (_, data) = emit(loader, PlayerHurting::INDEX, hurting.clone());
            postcard::from_bytes::<PlayerHurting>(&data).unwrap().allowed
        };
        assert!(!hurt(&mut loader, &mut emit));
        // An error changes nothing and the plugin goes on.
        assert!(!emit(&mut loader, PlayerJoined::INDEX, vec![1]).0);
        assert!(!hurt(&mut loader, &mut emit));
        assert_eq!(loader.command(0, &CommandCall::default(), &mut Named), Ok("My server".into()));
        assert!(!loader.describe().contains("broke"));
        // One that hangs is stopped for good.
        assert!(!emit(&mut loader, PlayerLeft::INDEX, vec![1]).0);
        assert!(hurt(&mut loader, &mut emit));
        assert!(loader.describe().contains("It broke"), "{}", loader.describe());
        assert!(loader.command(0, &CommandCall::default(), &mut Named).unwrap_err().contains("does not run"));
        loader.tick(Tick::default(), &mut Named);

        // Reloading takes what was compiled, unless the file is another one.
        loader.reload(Tick::default(), &mut Named);
        assert!(!hurt(&mut loader, &mut emit));
        assert_eq!(compiled(), first);
        std::fs::write(folder.join("one.wasm"), plugin("two")).unwrap();
        loader.reload(Tick::default(), &mut Named);
        assert!(loader.describe().contains("- two 1"));
        assert!(compiled().len() == 1 && compiled() != first);
        let _ = std::fs::remove_dir_all(&root);
    }
}
