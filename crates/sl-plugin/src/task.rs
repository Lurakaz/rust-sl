//! Work on other threads, and the way back to the server.
use crate::timer::own;
use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::mpsc::Sender;

pub(crate) type Done = Box<dyn FnOnce(&mut dyn Any) + Send>;
thread_local! {
    /// The way back to the plugin that runs on this thread now.
    pub(crate) static CURRENT: RefCell<Option<Sender<Done>>> = const { RefCell::new(None) };
}

/// Runs `work` on a new thread and then `done`, with its result, on the server's.
///
/// ```no_run
/// # use sl_plugin::prelude::*;
/// # struct MyPlugin { motd: String }
/// # fn f() {
/// task::spawn(
///     || std::fs::read_to_string("motd.txt"),
///     |p: &mut MyPlugin, text| p.motd = text.unwrap_or_default(),
/// );
/// # }
/// ```
pub fn spawn<P: 'static, T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut P, T) + Send + 'static,
) {
    let handle = handle::<P>();
    std::thread::spawn(move || {
        let result = work();
        handle.run(move |p| done(p, result));
    });
}

/// Lets other threads, like those of a web server, run something on the server's thread.
pub struct Handle<P>(Sender<Done>, PhantomData<fn(&mut P)>);
impl<P> Clone for Handle<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), PhantomData)
    }
}
impl<P: 'static> Handle<P> {
    /// Runs `f` with the plugin in the next frame. Nothing happens if the plugin was disabled.
    pub fn run(&self, f: impl FnOnce(&mut P) + Send + 'static) {
        let _ = self.0.send(Box::new(move |plugin: &mut dyn Any| f(own(plugin))));
    }
}
/// A handle of the plugin whose handler, command or timer is running.
pub fn handle<P: 'static>() -> Handle<P> {
    let sender = CURRENT.with_borrow(|c| c.clone());
    let sender = sender.expect("tasks start on the server's thread, from a handler, command or timer");
    Handle(sender, PhantomData)
}
