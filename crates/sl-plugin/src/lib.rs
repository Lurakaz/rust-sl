//! Patina, the plugin API of rust-sl, the SCP: Secret Laboratory server in Rust.
//!
//! A plugin is a library (`.dll` or `.so`) the server loads at start. It listens to events,
//! adds commands and changes the game through safe Rust, without .NET.
//!
//! ```no_run
//! use sl_plugin::prelude::*;
//!
//! #[derive(Default, Serialize, Deserialize)]
//! struct Config {
//!     greeting: String,
//! }
//!
//! struct Greeter {
//!     config: Config,
//!     joined: u32,
//! }
//!
//! impl Plugin for Greeter {
//!     type Config = Config;
//!
//!     fn enable(config: Config, hooks: &mut Hooks<Self>) -> Result<Self> {
//!         hooks.on(Self::greet);
//!         hooks.on(|_, e: &mut PlayerHurting| {
//!             if e.player.role() == RoleTypeId::Tutorial {
//!                 e.cancel();
//!             }
//!         });
//!         hooks.command(Command::new("joined").description("Counts the players who came"), |p, _| {
//!             Ok(format!("{} players joined", p.joined))
//!         });
//!         Ok(Self { config, joined: 0 })
//!     }
//! }
//!
//! impl Greeter {
//!     fn greet(&mut self, e: &mut PlayerJoined) {
//!         self.joined += 1;
//!         e.player.broadcast(&self.config.greeting, 10, false);
//!         let player = e.player;
//!         timer::after(30., move |_: &mut Self| player.hint("Have fun!", 5.));
//!     }
//! }
//!
//! sl_plugin::export_plugin!(Greeter);
//! # fn main() {}
//! ```
//!
//! The `Cargo.toml` needs `crate-type = ["cdylib"]` under `[lib]`. Panics are caught and
//! logged, as long as the profile does not have `panic = "abort"`.
//!
//! Everything runs on the thread of the server, so a handler that takes long stops the game.
//! [`task::spawn`] moves slow work, like web requests, to another thread.

#[doc(hidden)]
pub mod abi;
pub mod api;
pub mod command;
pub mod events;
#[doc(hidden)]
pub mod host;
pub mod log;
pub mod math;
mod runtime;
pub mod settings;
pub mod task;
pub mod timer;
pub mod types;

pub use runtime::{config_dir, data_dir, Hooks, Plugin, Priority};
#[doc(hidden)]
pub use runtime::{exports, instance};
pub use serde;

pub type Error = Box<dyn std::error::Error>;
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What most plugins need: `use sl_plugin::prelude::*;`
pub mod prelude {
    pub use crate::api::*;
    pub use crate::command::{Command, CommandCall, CommandOrigin};
    pub use crate::events::*;
    pub use crate::math::{Color, Look, Quat, Vec3};
    pub use crate::settings::{Setting, SettingAnswer, SettingKind};
    pub use crate::types::*;
    pub use crate::{debug, error, info, warn};
    pub use crate::{task, timer, Error, Hooks, Plugin, Priority, Result};
    pub use serde::{Deserialize, Serialize};
}

/// Makes the library a plugin. The name, version, authors and description come from its
/// `Cargo.toml`; a second argument replaces the name.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        $crate::export_plugin!($plugin, env!("CARGO_PKG_NAME"));
    };
    ($plugin:ty, $name:expr) => {
        #[unsafe(no_mangle)]
        pub static RUSTSL_PLUGIN: $crate::abi::Exports = $crate::exports::<$plugin>(cfg!(panic = "unwind"), {
            extern "C" fn create() -> *mut ::std::ffi::c_void {
                $crate::instance::<$plugin>(
                    $name,
                    env!("CARGO_PKG_VERSION"),
                    env!("CARGO_PKG_AUTHORS"),
                    env!("CARGO_PKG_DESCRIPTION"),
                )
            }
            create
        });
    };
}
