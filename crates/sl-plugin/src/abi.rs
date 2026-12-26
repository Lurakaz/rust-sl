//! The C interface between the server and a plugin library.
//!
//! Both sides are compiled apart, maybe by different compilers, so nothing but C types, function
//! pointers and serialized bytes crosses the border. Each side copies the bytes it is given
//! and frees only its own memory.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::cell::Cell;
use std::ffi::c_void;

/// The layout of the structs of this module.
pub const ABI: u32 = 1;
/// The events and calls. A server loads plugins made for its own major version and a minor
/// version up to its own.
pub const API_VERSION: (u16, u16) = (1, 1);
/// The static every plugin library exports.
pub const SYMBOL: &str = "RUSTSL_PLUGIN";

/// Takes the bytes of an answer.
pub type Sink = unsafe extern "C" fn(out: *mut c_void, data: *const u8, len: usize);

/// The server, lent to the plugin while it runs one of its functions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostRef {
    pub ctx: *mut c_void,
    pub call: unsafe extern "C" fn(
        ctx: *mut c_void,
        id: u32,
        args: *const u8,
        len: usize,
        sink: Sink,
        out: *mut c_void,
    ) -> i32,
}

/// What a plugin library exports as [`SYMBOL`].
#[repr(C)]
pub struct Exports {
    pub abi: u32,
    pub api: [u16; 2],
    /// Whether panics unwind, so the plugin can catch them.
    pub unwinds: u32,
    pub create: unsafe extern "C" fn() -> *mut c_void,
    pub call: unsafe extern "C" fn(
        plugin: *mut c_void,
        op: u32,
        index: u32,
        data: *const u8,
        len: usize,
        host: *const HostRef,
        sink: Sink,
        out: *mut c_void,
    ) -> i32,
    pub destroy: unsafe extern "C" fn(plugin: *mut c_void),
}

/// The operations of [`Exports::call`].
pub mod op {
    pub const INFO: u32 = 0;
    pub const ENABLE: u32 = 1;
    pub const EVENT: u32 = 2;
    pub const COMMAND: u32 = 3;
    pub const TICK: u32 = 4;
    pub const DISABLE: u32 = 5;
}
/// The results of both `call` functions.
pub mod status {
    pub const OK: i32 = 0;
    /// The plugin panicked; the bytes are its message.
    pub const PANICKED: i32 = 1;
    /// The other side does not know the operation, or could not read its arguments.
    pub const UNKNOWN: i32 = 2;
}

/// Names and signatures hash to the same number on both sides, whatever else changed.
pub const fn id(name: &str) -> u32 {
    let bytes = name.as_bytes();
    let mut hash = 0x811c_9dc5u32;
    let mut i = 0;
    while i < bytes.len() {
        // stringify! may put spaces in different places.
        if bytes[i] != b' ' && bytes[i] != b'\n' {
            hash = (hash ^ bytes[i] as u32).wrapping_mul(0x0100_0193);
        }
        i += 1;
    }
    hash
}

/// # Safety
/// `out` is the `Vec<u8>` given along with this sink, and `data` holds `len` bytes.
pub unsafe extern "C" fn collect(out: *mut c_void, data: *const u8, len: usize) {
    (*out.cast::<Vec<u8>>()).extend_from_slice(bytes(data, len));
}

/// # Safety
/// `data` holds `len` bytes for as long as the result is used. It can be null if `len` is 0.
pub unsafe fn bytes<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(data, len)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Info {
    pub name: String,
    pub version: String,
    pub authors: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Folders {
    /// Holds `config.toml`.
    pub config: String,
    pub data: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// `(event, priority)` of every handler, in the order of their indices.
    pub handlers: Vec<(u32, i8)>,
    pub commands: Vec<crate::command::Command>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Tick {
    /// Seconds since the server started, as the game counts them.
    pub now: f64,
    /// Counts up with every round restart.
    pub round: u32,
}

thread_local! {
    static HOST: Cell<Option<HostRef>> = const { Cell::new(None) };
}

/// Lends the server to the calls of this thread until it is dropped.
pub(crate) struct Lent(Option<HostRef>);
impl Lent {
    pub fn new(host: HostRef) -> Self {
        Self(HOST.replace(Some(host)))
    }
}
impl Drop for Lent {
    fn drop(&mut self) {
        HOST.set(self.0);
    }
}
pub(crate) fn on_server_thread() -> bool {
    HOST.get().is_some()
}

/// Asks the server something. Unknown calls answer with the default value.
pub(crate) fn request<A: Serialize, R: DeserializeOwned + Default>(id: u32, args: &A) -> R {
    let Some(host) = HOST.get() else {
        panic!(
            "the server can only be used on its own thread, from a handler, command or timer. \
             Use a sl_plugin::task::Handle to get back to it from another thread"
        );
    };
    let mut stack = [0; 256];
    let heap;
    let args: &[u8] = match postcard::to_slice(args, &mut stack) {
        Ok(args) => args,
        Err(_) => {
            heap = postcard::to_stdvec(args).expect("arguments serialize");
            &heap
        }
    };
    let mut out = Vec::new();
    // SAFETY: the server lent `host` to this thread for as long as it stays in HOST, and
    // `collect` gets the Vec it expects.
    let status = unsafe {
        (host.call)(host.ctx, id, args.as_ptr(), args.len(), collect, (&raw mut out).cast())
    };
    if status != status::OK {
        return R::default();
    }
    postcard::from_bytes(&out).unwrap_or_default()
}
