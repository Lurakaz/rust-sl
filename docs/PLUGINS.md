# Plugins

**Patina** is the plugin API of rust-sl. The name is that of the layer that forms on metal and
protects it. It makes two kinds of plugins:

- **In Rust.** A native library (`.dll` on Windows, `.so` on Linux) that runs inside the server and
  costs about as much as the same code in the server would. This page tells how to write one.
- **In C#**, or another language that compiles to WebAssembly (`.wasm`). One file runs everywhere.
  This is experimental, and [PLUGINS-CSHARP.md](PLUGINS-CSHARP.md) tells how to write one.

Neither needs .NET on the server. LabAPI and EXILED plugins are made for the official server and do
not load.

> [!WARNING]
> A native plugin is a program with every right the server has. One in WebAssembly only reaches its
> own folders and the web, but it can do everything in the game. Only install the ones you trust.

## Installing

Everything is in the `RustSL` folder of the server's data folder
(`%AppData%\SCP Secret Laboratory` on Windows, `~/.config/SCP Secret Laboratory` on Linux):

| Path | Holds |
|---|---|
| `plugins/global/` | plugins for every server of this computer |
| `plugins/<port>/` | plugins for the server on that port |
| `configs/<port>/<plugin>/config.toml` | the settings of a plugin, written on its first start |
| `configs/<port>/permissions.toml` | which group may use which plugin commands |
| `data/<port>/<plugin>/` | files the plugin saves |

`plugins` in the server console or the Remote Admin panel lists what is loaded, with the time each
plugin takes per frame. `plugins reload` stops all plugins and loads the ones that are in the
folders now; the old files can be replaced while the server runs.

`permissions.toml` uses the groups of `config_remoteadmin.txt`:

```toml
[default]            # everybody
permissions = []

[owner]
permissions = ["*"]

[admin]
inherits = ["moderator"]
permissions = ["example.*"]
```

## Writing one

You need stable Rust. Make a library with `cargo new --lib greeter`:

```toml
[package]
name = "greeter"
version = "1.0.0"
edition = "2021"
authors = ["You"]
description = "Says hello"

[lib]
crate-type = ["cdylib"]

[dependencies]
sl-plugin = { git = "https://github.com/rustsl-labs/rust-sl" }
serde = { version = "1", features = ["derive"] }
```

```rust
use sl_plugin::prelude::*;

#[derive(Serialize, Deserialize)]
struct Config {
    greeting: String,
}
impl Default for Config {
    fn default() -> Self {
        Self { greeting: "Welcome!".into() }
    }
}

struct Greeter {
    config: Config,
    joined: u32,
}

impl Plugin for Greeter {
    type Config = Config;

    fn enable(config: Config, hooks: &mut Hooks<Self>) -> Result<Self> {
        hooks.on(Self::greet);
        hooks.on(|_, e: &mut PlayerHurting| {
            if e.player.role() == RoleTypeId::Tutorial {
                e.cancel();
            }
        });
        hooks.command(Command::new("joined").description("Counts the players who came"), |p, _| {
            Ok(format!("{} players joined", p.joined))
        });
        Ok(Self { config, joined: 0 })
    }
}

impl Greeter {
    fn greet(&mut self, e: &mut PlayerJoined) {
        self.joined += 1;
        e.player.broadcast(&self.config.greeting, 10, false);
    }
}

sl_plugin::export_plugin!(Greeter);
```

`cargo build --release` leaves the library in `target/release`. Copy it to a `plugins` folder and
start the server. [`plugins/example`](../plugins/example/src/lib.rs) is a longer one, with a
command, a timer, a menu and kill streaks.

On Windows, put this in `.cargo/config.toml` of your plugin. Without it the `.dll` only loads where
the Visual C++ Redistributable is installed, and a fresh Windows Server does not have it:

```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "target-feature=+crt-static"]
```

`cargo doc -p sl-plugin --open` shows every event, function and type.

### Events

`hooks.on` takes a function with the event as its argument. Most things have two events:

- `PlayerHurting` comes **before**. `e.cancel()` keeps it from happening, and the fields its
  documentation names can be changed.
- `PlayerHurt` comes **after**, once it has really happened.

`hooks.on_with(Priority::High, ...)` decides who goes first when several plugins listen to the same
event. An event nobody listens to costs nothing.

### Changing the game

`Player`, `Item`, `Pickup`, `Door`, `Room` and the others are small handles that can be copied and
kept. Their functions ask the server or change something:

```rust
for player in Player::all() {
    if player.is_scp() && player.health() < 100. {
        player.heal(50.);
        player.hint("A plugin feels sorry for you.", 5.);
    }
}
if let Some(gate) = map::door("GATE_B") {
    gate.lock(DoorLock::ADMIN);
}
cassie::say("pitch_0.9 attention", Some("Attention"), true);
```

Questions are answered at once. **Changes happen right after the handler returns**, so
`player.set_health(50.)` followed by `player.health()` still gives the old value. Handles of things
that are gone are harmless: questions give an empty answer and changes do nothing.

`map::target` tells what a ray hits first, which can be a player, a pickup, the button of a door or
lift, or a locker:

```rust
let (eyes, look) = (player.eye_position(), player.look().direction());
if let Some((Target::DoorButton(door), _)) = map::target(eyes, look, 5., Some(player)) {
    player.hint(&format!("This door asks for {:?}", door.permissions()), 3.);
}
```

The modules `server`, `round`, `map`, `warhead`, `decontamination`, `cassie`, `respawn`, `scp914`,
`scp079`, `intercom` and `settings` cover the rest. Whatever has no function of its own can be done
with a command, through `server::run_command`.

### Time and threads

Handlers run on the thread of the game, 60 times per second. One that takes more than 50 ms gets a
line in the log.

- `timer::after(5., |p: &mut Greeter| ...)` runs something once and `timer::every` again and again.
  `.this_round()` stops it when the round restarts.
- `task::spawn(work, done)` runs `work` on another thread, for web requests or databases, and then
  `done` with its result on the thread of the game.

### Between plugins

`publish("topic", &value)` sends a value to every plugin that listens to `PluginMessage`, and
`message.read::<T>()` reads it.

### Errors

A panic is caught and logged with the event it came from, and the server goes on. That does not work
if the plugin's profile has `panic = "abort"`; the server warns about it.

`info!`, `warn!`, `error!` and `debug!` write in the log of the server. They work from every thread.

## Versions

A plugin only has to be built again when the API changes something it uses. Every event and every
function has a number made from its name and its arguments. If a server does not know one, it says so
in the log when the plugin loads or uses it, and the rest of the plugin works.

Build a Linux plugin on a distribution as old as the server's, or in the `rust:1-bookworm` image,
because it needs the glibc it was linked with.

## What plugins may see

The Community Server Guidelines of the game apply to plugins too. Players with
`player.do_not_track()` must not have anything about them stored, and addresses are private.
Authentication tokens are not part of the API.

## License

`sl-plugin` and the example are under [0BSD](../crates/sl-plugin/LICENSE), which asks for nothing,
not even credit. Your plugin can have any license, also a closed one. The server itself stays under
[CC BY-NC-SA 4.0](../LICENSE), and the rules of Northwood Studios apply either way.
