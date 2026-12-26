//! Runs something later, or again and again.
use std::any::Any;
use std::cell::{Cell, RefCell};

/// Gets the plugin.
pub(crate) type Run = Box<dyn FnMut(&mut dyn Any)>;
pub(crate) struct Entry {
    pub id: u64,
    /// Seconds until the first run.
    pub delay: f64,
    pub every: Option<f64>,
    pub this_round: bool,
    pub run: Run,
}
thread_local! {
    /// What the running handler asked for.
    static NEW: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    static CANCELLED: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// A timer that was started. Dropping this does not stop it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Timer(u64);
impl Timer {
    /// Stops the timer. Nothing happens if it is over.
    pub fn cancel(self) {
        CANCELLED.with_borrow_mut(|c| c.push(self.0));
    }
    /// Stops the timer when the round restarts.
    pub fn this_round(self) -> Self {
        NEW.with_borrow_mut(|new| {
            if let Some(entry) = new.iter_mut().find(|e| e.id == self.0) {
                entry.this_round = true;
            }
        });
        self
    }
}

/// Runs `f` once, in `seconds`. The argument of `f` is the plugin, so write its type:
/// `timer::after(5., |p: &mut MyPlugin| p.count += 1)`.
pub fn after<P: 'static>(seconds: f32, f: impl FnOnce(&mut P) + 'static) -> Timer {
    let mut f = Some(f);
    start(seconds, None, move |p: &mut P| {
        if let Some(f) = f.take() {
            f(p);
        }
    })
}
/// Runs `f` every `seconds`, for the first time after `seconds`. 0 runs it every frame.
pub fn every<P: 'static>(seconds: f32, f: impl FnMut(&mut P) + 'static) -> Timer {
    start(seconds, Some(seconds.max(0.).into()), f)
}
fn start<P: 'static>(seconds: f32, every: Option<f64>, mut f: impl FnMut(&mut P) + 'static) -> Timer {
    assert!(
        crate::abi::on_server_thread(),
        "timers start on the server's thread, from a handler, command or timer"
    );
    let id = NEXT.get();
    NEXT.set(id + 1);
    let run = Box::new(move |plugin: &mut dyn Any| f(own(plugin)));
    NEW.with_borrow_mut(|n| {
        n.push(Entry { id, delay: seconds.max(0.).into(), every, this_round: false, run })
    });
    Timer(id)
}
/// The plugin behind the argument of a closure that waited somewhere without its type.
pub(crate) fn own<P: 'static>(plugin: &mut dyn Any) -> &mut P {
    plugin.downcast_mut().unwrap_or_else(|| {
        panic!("the closure of a timer or task takes {}, which is not this plugin", std::any::type_name::<P>())
    })
}
pub(crate) fn take_new() -> Vec<Entry> {
    NEW.take()
}
pub(crate) fn take_cancelled() -> Vec<u64> {
    CANCELLED.take()
}
