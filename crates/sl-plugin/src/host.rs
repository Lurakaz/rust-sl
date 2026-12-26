//! What the game and the loader of plugins need of each other.
use crate::abi::{self, status, HostRef, Lent, Tick};
use crate::command::{Command, CommandCall};
use std::ffi::c_void;

/// Answers the calls of plugins.
pub trait Caller {
    /// False if the call is unknown.
    fn call(&mut self, id: u32, args: &[u8], out: &mut Vec<u8>) -> bool;
}

/// Runs something as if the server had called the plugin, so it can use the API. For tests.
pub fn lend<T>(mut server: &mut dyn Caller, f: impl FnOnce() -> T) -> T {
    unsafe extern "C" fn call(ctx: *mut c_void, id: u32, args: *const u8, len: usize, sink: abi::Sink, out: *mut c_void) -> i32 {
        // SAFETY: `ctx` is the server below, borrowed until `f` is done, and `args` holds
        // `len` bytes.
        let (server, args) = unsafe { (&mut *ctx.cast::<&mut dyn Caller>(), abi::bytes(args, len)) };
        let mut answer = Vec::new();
        if !server.call(id, args, &mut answer) {
            return status::UNKNOWN;
        }
        // SAFETY: `out` came along with `sink`.
        unsafe { sink(out, answer.as_ptr(), answer.len()) };
        status::OK
    }
    let _lent = Lent::new(HostRef { ctx: (&raw mut server).cast(), call });
    f()
}

/// Whether a group of the Remote Admin config has a permission.
pub type Permitted = std::rc::Rc<dyn Fn(Option<&str>, &str) -> bool>;

/// The loaded plugins.
pub trait Plugins {
    /// Whether anybody listens to each event, by its index.
    fn listened(&self) -> Vec<bool>;
    /// Shows the event at an index of [`EVENTS`](crate::events::EVENTS) to its listeners, who
    /// may change it.
    fn emit(&mut self, event: usize, data: &mut Vec<u8>, server: &mut dyn Caller);
    /// Runs timers and tasks.
    fn tick(&mut self, tick: Tick, server: &mut dyn Caller);
    /// The commands of every plugin.
    fn commands(&self) -> Vec<Command>;
    /// Runs the command at an index of [`Self::commands`].
    fn command(&mut self, index: usize, call: &CommandCall, server: &mut dyn Caller) -> Result<String, String>;
    /// Reads `permissions.toml`, also while a plugin runs.
    fn permissions(&self) -> Permitted;
    /// Stops every plugin, reads the folders again and starts what is there.
    fn reload(&mut self, tick: Tick, server: &mut dyn Caller);
    /// Stops every plugin.
    fn stop(&mut self, server: &mut dyn Caller);
    /// The list of the `plugins` command.
    fn describe(&self) -> String;
}
