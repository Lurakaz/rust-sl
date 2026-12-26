//! Loads the library like the server does, with a server made of paper.
use sl_plugin::abi::{id, Tick};
use sl_plugin::command::{CommandCall, CommandOrigin};
use sl_plugin::events::{Event, *};
use sl_plugin::host::{Caller, Plugins};
use sl_plugin::prelude::*;
use sl_plugins::{Loader, Paths};
use std::path::PathBuf;

#[derive(Default)]
struct Paper {
    calls: Vec<(u32, Vec<u8>)>,
    answers: Vec<(u32, Vec<u8>)>,
}
impl Paper {
    fn answer<T: Serialize>(&mut self, call: &str, value: T) {
        self.answers.push((id(call), postcard::to_stdvec(&value).unwrap()));
    }
    /// The arguments of the calls with this name since the last look.
    fn took<T: serde::de::DeserializeOwned>(&mut self, call: &str) -> Vec<T> {
        let mut found = Vec::new();
        self.calls.retain(|(c, args)| {
            let mine = *c == id(call);
            if mine {
                found.push(postcard::from_bytes(args).unwrap());
            }
            !mine
        });
        found
    }
}
impl Caller for Paper {
    fn call(&mut self, id: u32, args: &[u8], out: &mut Vec<u8>) -> bool {
        self.calls.push((id, args.into()));
        if let Some((_, answer)) = self.answers.iter().find(|a| a.0 == id) {
            out.extend(answer);
        } else if sl_plugin::api::is_change(id) == Some(false) {
            // An empty text, zero or an empty list.
            out.push(0);
        }
        true
    }
}
fn emit<E: Event>(loader: &mut Loader, server: &mut Paper, event: E) -> E {
    let mut data = postcard::to_stdvec(&event).unwrap();
    loader.emit(E::INDEX, &mut data, server);
    postcard::from_bytes(&data).unwrap()
}
/// Cargo builds the cdylib along with this test, but does not say where.
fn library() -> PathBuf {
    let name = format!("{}example{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let exe = std::env::current_exe().unwrap();
    // target/debug/build/example/<hash>/out/load-<hash>, or target/debug/deps/load-<hash>
    // for older versions of Cargo.
    let mut found: Vec<PathBuf> = vec![exe.with_file_name(&name)];
    let units = exe.ancestors().nth(3).and_then(|d| d.read_dir().ok()).into_iter().flatten().flatten();
    found.extend(units.map(|u| u.path().join("out").join(&name)));
    let built = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).ok();
    found.into_iter().filter(|p| p.exists()).max_by_key(built).expect("the cdylib of the example")
}

#[test]
fn the_server_loads_and_runs_the_example() {
    let root = std::env::temp_dir().join(format!("sl-plugins-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("plugins/global");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(library(), folder.join(library().file_name().unwrap())).unwrap();
    std::fs::write(folder.join(format!("broken{}", std::env::consts::DLL_SUFFIX)), "no library").unwrap();

    let (mut server, mut loader) = (Paper::default(), Loader::new(Paths { root: root.clone(), port: 7777 }));
    loader.load(Tick::default(), &mut server);
    assert!(loader.describe().starts_with("1 plugin(s):\n- Example 1.0.0 by rust-sl"), "{}", loader.describe());
    let menus: Vec<(Vec<Setting>,)> = server.took("settings::define(Vec<Setting>,)");
    assert_eq!(menus[0].0.len(), 2);
    let config = std::fs::read_to_string(root.join("configs/7777/Example/config.toml")).unwrap();
    assert!(config.contains("streak = 5"), "{config}");
    assert!(root.join("data/7777/Example").is_dir() && root.join("configs/7777/permissions.toml").is_file());

    // Events reach the listeners, and what they change comes back.
    let listened = loader.listened();
    assert!(listened[PlayerJoined::INDEX] && !listened[PlayerHurting::INDEX]);
    server.answer("Player.nickname()String", "Hubert");
    emit(&mut loader, &mut server, PlayerJoined { player: Player(5) });
    let shown: Vec<(u32, (String, u16, bool))> = server.took("Player.broadcast(&str,u16,bool,)");
    assert_eq!(shown, [(5, ("<color=yellow>Welcome, Hubert!</color>".into(), 8, false))]);
    server.answer("Player.is_dummy()bool", true);
    let door = PlayerInteractingDoor { player: Player(5), door: Door(3), can_open: false, allowed: true };
    assert!(emit(&mut loader, &mut server, door).can_open);

    // Commands get their arguments and answer.
    let commands = loader.commands();
    let size = commands.iter().position(|c| c.matches("SIZE", false)).unwrap();
    assert!(commands.iter().any(|c| c.matches("streak", true)) && !commands[size].matches("size", true));
    let call = |args: &[&str]| CommandCall {
        player: None,
        origin: CommandOrigin::ServerConsole,
        name: "size".into(),
        args: args.iter().map(|s| s.to_string()).collect(),
    };
    assert_eq!(loader.command(size, &call(&[]), &mut server), Err("Missing argument: player".into()));
    assert_eq!(loader.command(size, &call(&["9", "2"]), &mut server), Err("No player found: 9".into()));
    server.answer("server::select(&str,)Vec<Player>", vec![Player(5)]);
    assert_eq!(loader.command(size, &call(&["2", "2"]), &mut server), Ok("Changed the size of 1 player(s).".into()));
    let scaled: Vec<(u32, (Vec3,))> = server.took("Player.set_scale(Vec3,)");
    assert_eq!(scaled, [(5, (Vec3::new(2., 2., 2.),))]);

    // Timers follow the clock of the server.
    server.answer("server::players()Vec<Player>", vec![Player(5)]);
    let mut hints = |loader: &mut Loader, now| {
        loader.tick(Tick { now, round: 0 }, &mut server);
        server.took::<(u32, (String, f32))>("Player.hint(&str,f32,)").len()
    };
    assert_eq!([119., 121., 200., 241.].map(|now| hints(&mut loader, now)), [0, 1, 0, 1]);

    // Reloading reads the settings again.
    std::fs::write(root.join("configs/7777/Example/config.toml"), "greeting = \"Hi\"\n").unwrap();
    loader.reload(Tick::default(), &mut server);
    emit(&mut loader, &mut server, PlayerJoined { player: Player(5) });
    let shown: Vec<(u32, (String, u16, bool))> = server.took("Player.broadcast(&str,u16,bool,)");
    assert_eq!(shown[0].1 .0, "Hi");
    loader.stop(&mut server);
    assert_eq!(loader.describe(), "No plugins are loaded.");
    let _ = std::fs::remove_dir_all(&root);
}
