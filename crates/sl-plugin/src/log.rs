//! Lines for the console and the log of the server. They work from every thread.
use std::sync::Mutex;

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Level {
    Error = 1,
    Warn,
    Info,
    Debug,
}

/// Lines of other threads, until the next frame.
static WAITING: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

#[doc(hidden)]
pub fn write(level: Level, text: String) {
    if crate::abi::on_server_thread() {
        crate::api::server::log(level as u8, &text);
    } else if let Ok(mut waiting) = WAITING.lock() {
        waiting.push((level, text));
    }
}
pub(crate) fn flush() {
    let waiting = WAITING.lock().map(|mut w| std::mem::take(&mut *w)).unwrap_or_default();
    for (level, text) in waiting {
        write(level, text);
    }
}

/// Logs a line, with the name of the plugin before it. Works like `println!`.
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Info, format!($($arg)*)) };
}
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Warn, format!($($arg)*)) };
}
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Error, format!($($arg)*)) };
}
/// Only shows when the server runs with `RUST_LOG=debug`.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => { $crate::log::write($crate::log::Level::Debug, format!($($arg)*)) };
}
