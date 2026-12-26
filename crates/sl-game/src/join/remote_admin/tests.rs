use super::*;
use crate::{
    state::{PlayerId, ReferenceHub, Text},
    test_support::Lobby,
    wire, Game,
};
use aes_gcm::{
    aead::{consts::U32, Aead, KeyInit},
    aes::Aes256,
    AesGcm,
};
use sl_core::EntityStore;
use sl_mirror::{
    compression::decompress_var_uint,
    messages::{RpcMessage, SpawnMessage},
    NetworkMessage, NetworkReader, NetworkWriter,
};

#[tokio::test]
async fn reference_hub_id_in_owner_and_observer_spawn_and_delta() {
    let mut l = Lobby::new(2, Default::default()).await;
    let a = l.players[0];
    for viewer in l.players.clone() {
        let spawns = l.outgoing(viewer, SpawnMessage::FULL_NAME);
        for &id in &l.players {
            let spawn = spawns
                .iter()
                .filter_map(|p| SpawnMessage::unpack(&mut NetworkReader::new(p)).ok())
                .find(|s| s.net_id == id)
                .unwrap();
            assert_eq!(spawn.is_owner, viewer == id);
            let mut payload = NetworkReader::new(spawn.payload.unwrap());
            let components = decompress_var_uint(&mut payload).unwrap();
            assert_ne!(components & (1 << 16), 0);
            for index in 0..16 {
                if components & (1 << index) != 0 {
                    let n = payload.read_u8().unwrap();
                    payload.read_bytes(n.into()).unwrap();
                }
            }
            assert_eq!(payload.read_u8().unwrap(), 1);
            assert_eq!(
                i32::from(payload.read_u8().unwrap()),
                l.world.player_id(id).unwrap()
            );
        }
    }
    l.world.edit::<ReferenceHub>(a, 16, 1).id = PlayerId(510);
    let mut w = NetworkWriter::new();
    l.world.serialize(a, 16, &mut w, false).unwrap();
    let mut delta = NetworkReader::new(w.as_slice());
    assert_eq!(delta.read_u64().unwrap(), 0); // SyncObjects
    assert_eq!(delta.read_u64().unwrap(), 1); // _playerId
    assert_eq!(delta.read_bytes(3).unwrap(), [255, 255, 0]);
}

#[tokio::test]
async fn owner_group_opens_panel_and_sends_one_catalog() {
    let mut l = Lobby::new(2, Default::default()).await;
    let a = l.players[0];
    l.drain();
    l.world.permissions=permissions::Permissions::load(&sl_config::YamlConfig::from_text("Roles: [owner]\nowner_color: red\nowner_badge: Owner\nMembers:\n - 42@steam: owner\nPermissions:\n - GameplayData: [owner]\n - PlayersManagement: [owner]"));
    l.world.sessions.get_mut(&a).unwrap().user = Some("42@steam".into());
    for _ in 0..2 {
        l.world.refresh_local(&mut l.server, a, false);
    }
    let rpc = l.outgoing(a, RpcMessage::FULL_NAME);
    let messages: Vec<_> = rpc
        .iter()
        .map(|b| RpcMessage::unpack(&mut NetworkReader::new(b)).unwrap())
        .collect();
    let list: Vec<_> = messages
        .iter()
        .filter(|m| m.function_hash == (-1693762298i32) as u16)
        .collect();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].component_index, 9);
    assert_eq!(list[0].payload, Some(&permissions::commands(&[])[..]));
    assert!(messages
        .iter()
        .any(|m| m.function_hash == (-586263322i32) as u16
            && m.component_index == 0
            && m.payload == Some(&[1][..])));
    assert!(!l
        .outgoing(l.players[1], RpcMessage::FULL_NAME)
        .iter()
        .any(|b| RpcMessage::unpack(&mut NetworkReader::new(b))
            .unwrap()
            .function_hash
            == (-1693762298i32) as u16));
}

fn request(l: &mut Lobby, counter: u32, query: &str) -> Vec<(u8, String)> {
    let viewer = l.players[0];
    let conn = l.conn(viewer);
    let key = [12u8; 32];
    l.world.sessions.get_mut(&viewer).unwrap().channel.key = Some(key);
    let cipher = AesGcm::<Aes256, U32>::new(&key.into());
    let mut payload = vec![0];
    payload.extend(counter.to_be_bytes());
    payload.extend(query.as_bytes());
    let nonce = [counter as u8; 32];
    let mut wire_data = nonce.to_vec();
    wire_data.extend(cipher.encrypt(&nonce.into(), payload.as_slice()).unwrap());
    let mut body = NetworkWriter::new();
    body.write_u8(1);
    body.write_array(Some(&wire_data)).unwrap();
    l.world
        .on_message(
            &mut l.server,
            conn,
            sl_mirror::message_id(wire::ENVELOPE),
            &mut NetworkReader::new(body.as_slice()),
        )
        .unwrap();
    l.outgoing(viewer, wire::ENVELOPE)
        .iter()
        .filter_map(|bytes| {
            let mut r = NetworkReader::new(&bytes[2..]);
            assert_eq!(r.read_u8().unwrap(), 1);
            let data = r.read_array::<u8>().unwrap().unwrap();
            let (nonce, body) = data.split_at(32);
            let clear = cipher.decrypt(nonce.into(), body).unwrap();
            if clear[0] != 0 {
                return None;
            }
            let len = u32::from_be_bytes(clear[6..10].try_into().unwrap()) as usize;
            Some((
                clear[5],
                String::from_utf8(clear[10..10 + len].to_vec()).unwrap(),
            ))
        })
        .collect()
}

#[tokio::test]
async fn encrypted_roster_selection_and_clipboard_follow_viewer_rights() {
    let mut l = Lobby::new(2, Default::default()).await;
    let (a, b) = (l.players[0], l.players[1]);
    l.world.spawn_host(&mut l.server);
    l.set_role(b, Role::Scientist);
    l.world.edit::<NicknameSync>(a, 3, 8).nick = Text(Some("Zed".into()));
    l.world.edit::<NicknameSync>(b, 3, 8).nick = Text(Some("ÄdaRA_\n".into()));
    l.world.sessions.get_mut(&b).unwrap().mutes.0 = 1;
    l.drain();
    assert!(request(&mut l, 1, "$0 1 0 0").is_empty());
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << 9;
    let list = request(&mut l, 2, "$0 1 0 1");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, 1);
    let text = &list[0].1;
    assert!(text.starts_with("$0 \n<link=RA_Muted>"));
    assert!(text.contains("<color={RA_ClassColor}>(2) Äda</color>\n<link=RA_Admin>"));
    assert_eq!(text.lines().count(), 3);
    assert!(request(&mut l, 3, "$1 0 2.").is_empty());
    let selected = request(&mut l, 4, "$1 1 2.");
    assert_eq!(
        &selected[..3],
        &[
            (1, "$6 2 2".into()),
            (1, "$6 0 ".into()),
            (1, "$6 1 ".into())
        ]
    );
    assert_eq!(selected[3].0, 3);
    assert!(selected[3].1.contains("IP Address: [REDACTED]"));
    assert!(!selected[3].1.contains("Scientist"));
    assert_eq!(selected[4], (1, "$2 0 ".into()));
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    let selected = request(&mut l, 5, "$1 0 2.");
    assert!(selected[3].1.contains("Class: Scientist"));
    assert!(selected[3].1.contains("LocalRegular"));
    assert_eq!(selected[1].1, "$6 0 127.0.0.1");
    assert!(selected[4].1.starts_with("$2 0 ID_Offline_"));
    let selected = request(&mut l, 6, "$1 1 2.1.2.");
    assert_eq!(selected[0].1, "$6 2 2, 1, ");
    assert_eq!(selected.len(), 4);
    assert!(request(&mut l, 7, "$0 1 5 0").is_empty());
    l.world.round.round_lock = true;
    assert!(request(&mut l, 8, "$7 ")[0].1.starts_with("$7 $7 1,0,0,"));
}

#[tokio::test]
async fn northwood_staff_get_the_token_of_a_player() {
    use crate::{auth::Signed, join::reports::Identity};
    let mut l = Lobby::new(2, Default::default()).await;
    let [a, b] = [l.players[0], l.players[1]];
    l.world.edit::<NicknameSync>(b, 3, 8).nick = Text(Some("Mia Wong".into()));
    let signed = Signed { token: "dG9rZW4=".into(), signature: "c2ln".into() };
    l.world.sessions.get_mut(&b).unwrap().identity = Some(Identity { signed, pem: String::new() });
    l.drain();
    const TOKEN: &str = r#"{"token":"dG9rZW4=","signature":"c2ln"}"#;

    // Even an owner of the server isn't part of the global banning team.
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    assert!(request(&mut l, 1, "$5 1 2").is_empty());
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << 9;
    assert!(request(&mut l, 2, "$3 2.").is_empty());

    l.world.sessions.get_mut(&a).unwrap().global_kick = true;
    let found = format!("$5 1 {TOKEN}");
    // By id, by name, someone who isn't there and someone without a token.
    let queries = [("$5 1 2", &*found), ("$5 0 mia wong", &*found), ("$5 0 mia", "$5 0"), ("$5 1 1", "$5 0")];
    for (counter, (query, answer)) in (3..).zip(queries) {
        assert_eq!(request(&mut l, counter, query), [(1, answer.into())], "{query}");
    }

    let shown = request(&mut l, 7, "$3 2.");
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].0, 3);
    assert!(shown[0].1.starts_with("PlayerInfo#<color=white>Displayed Authentication token of player Mia Wong"));
    assert_eq!(shown[1], (1, format!("$2 1 {TOKEN}")));
    let missing = request(&mut l, 8, "$3 1.");
    assert_eq!(missing.len(), 1);
    assert!(missing[0].0 == 2 && missing[0].1.starts_with("PlayerInfo#Can't obtain auth token."));
}

#[tokio::test]
async fn commands_use_recyclable_ids_permissions_and_real_gameplay_handlers() {
    use crate::round::CommandSender;
    let mut l = Lobby::new(
        2,
        sl_config::GameConfig {
            spawn_protect_enabled: false,
            ..Default::default()
        },
    )
    .await;
    let [a, b] = [l.players[0], l.players[1]];
    // A host hub is required by ForceRole. A second layout is unnecessary.
    l.world.host = Some(9999);
    let run = |l: &mut Lobby, name: &str, args: &[&str]| {
        l.world
            .player_command(&mut l.server, CommandSender::Player(a), name, args)
            .unwrap()
    };
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << 3;
    assert!(!run(&mut l, "fc", &["2.", "ClassD"]).0);
    assert!(run(&mut l, "forceclass", &["1.", "6"]).0);
    assert_eq!(l.world.ra_role(a), Role::Scientist);
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    assert_eq!(
        run(&mut l, "fr", &["2.", "ClassD", "0"]),
        (true, "Done! Changed role of 1 player to ClassD!".into())
    );
    assert_eq!(l.world.current_role(b).unwrap().flags, 0);
    assert!(run(&mut l, "give", &["2.", "0.1."]).0);
    assert!(l.world.inventory(b).unwrap().items.len() >= 2);
    assert!(run(&mut l, "sethp", &["2.", "10"]).0);
    assert!(run(&mut l, "heal", &["2.", "25"]).0);
    assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), 35.);
    for cmd in ["god", "bm", "nc", "mute", "imute"] {
        assert!(run(&mut l, cmd, &["2.", "enable"]).0);
    }
    assert!(l.world.stats(b).unwrap().has_flag(admin::BYPASS_MODE));
    assert!(l.world.movement.permitted.contains(&b));
    assert_eq!(l.world.sessions[&b].mutes.0, 3);
    assert_eq!(
        run(&mut l, "kill", &["2."]).1,
        "Done! The request affected 0 players!"
    );
    assert!(run(&mut l, "god", &["2.", "off"]).0);
    assert_eq!(
        run(&mut l, "kill", &["2."]).1,
        "Done! The request affected 1 player!"
    );
    assert_eq!(l.world.ra_role(b), Role::Spectator);
    assert!(run(&mut l, "hidespec", &["1.", "true"]).0);
    l.world.spectate(b, a);
    assert_ne!(l.world.deaths.spectating.get(&b), Some(&a));
}

#[tokio::test]
async fn changing_group_updates_rights_and_revocation_is_not_additive() {
    let mut l = Lobby::new(2, Default::default()).await;
    let [a, b] = [l.players[0], l.players[1]];
    l.world.permissions = permissions::Permissions::load(&sl_config::YamlConfig::from_text(
        "Roles: [mod]\nmod_color: red\nmod_badge: Mod\nPermissions:\n - PlayersManagement: [mod]",
    ));
    l.world.sessions.get_mut(&a).unwrap().permissions = 1 << 10;
    l.drain();
    assert_eq!(request(&mut l, 1, "sg 2. mod")[0].0, 2);
    l.world.sessions.get_mut(&b).unwrap().channel.key = Some([1; 32]);
    assert_eq!(request(&mut l, 2, "sg 2. mod")[0].0, 3);
    assert_eq!(l.world.sessions[&b].permissions, 1 << 14);
    assert!(l.world.sessions[&b].commands_synced);
    assert_eq!(request(&mut l, 3, "setgroup 2. -1")[0].0, 3);
    assert_eq!(l.world.sessions[&b].permissions, 0);
    assert!(!l.world.sessions[&b].real_ids);
    assert_eq!(l.world.get::<ServerRoles>(b, 0).unwrap().text.0, None);
}

#[tokio::test]
async fn effects_cleanup_broadcast_and_dot_overwatch_are_permission_scoped() {
    use crate::{round::CommandSender, state::PlayerEffectsController};
    let mut l = Lobby::new(2, Default::default()).await;
    let [a, b] = [l.players[0], l.players[1]];
    l.world.host = Some(a);
    l.drain();
    let run = |l: &mut Lobby, name: &str, args: &[&str]| {
        l.world
            .player_command(&mut l.server, CommandSender::Player(a), name, args)
            .unwrap()
    };
    let effect = ["moveme", "20", "1.5", "2."];
    assert!(!run(&mut l, "pfx", &effect).0);
    assert!(!run(&mut l, "pbc", &["2.", "8", "Hello"]).0);
    l.world.client_command(&mut l.server, a, ".ow enable");
    assert_ne!(l.world.ra_role(a), Role::Overwatch);
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    assert!(run(&mut l, "pfx", &effect).0);
    let index = crate::MovementEffect::MovementBoost as usize;
    let intensity = |l: &Lobby| l.world.get::<PlayerEffectsController>(b, 2).unwrap().values[index];
    assert_eq!(intensity(&l), 20);
    l.world.update_movement(&mut l.server, 1.);
    assert_eq!(intensity(&l), 20);
    l.world.update_movement(&mut l.server, 0.5);
    assert_eq!(intensity(&l), 0);
    assert!(run(&mut l, "pbc", &["2.", "8", "Truncated", "Hello"]).0);
    let rpc = l.outgoing(b, RpcMessage::FULL_NAME);
    assert!(rpc
        .iter()
        .any(|p| RpcMessage::unpack(&mut NetworkReader::new(p))
            .is_ok_and(|m| m.function_hash == 624805019i32 as u16
                && m.payload.unwrap().ends_with(&[8, 0, 1]))));
    assert!(run(&mut l, "cleanup", &["bh", "123"]).0);
    let decals = l.outgoing(
        b,
        "CommandSystem.Commands.RemoteAdmin.Cleanup.DecalCleanupMessage",
    );
    assert_eq!(decals.len(), 3);
    assert_eq!(decals[1][2..], [3, 123, 0, 0, 0]);
    l.world.client_command(&mut l.server, a, ".ow enable");
    assert_eq!(l.world.ra_role(a), Role::Overwatch);
}

#[tokio::test]
async fn inventory_actions_use_serials_and_teleport_and_scale_only_act_on_the_target() {
    use crate::{round::CommandSender, state::Inventory};
    let mut l = Lobby::new(2, Default::default()).await;
    let [a, b] = [l.players[0], l.players[1]];
    l.set_role(a, Role::ClassD);
    l.set_role(b, Role::ClassD);
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    let run = |l: &mut Lobby, name: &str, args: &[&str]| {
        l.world
            .player_command(&mut l.server, CommandSender::Player(a), name, args)
            .unwrap()
    };
    assert!(run(&mut l, "strip", &["2."]).0);
    assert!(run(&mut l, "give", &["2.", "0.1"]).0);
    assert!(run(&mut l, "playerinventory", &["2."])
        .1
        .contains("KeycardScientist"));
    assert!(run(&mut l, "forceequip", &["2.", "1."]).0);
    assert_eq!(l.world.get::<Inventory>(b, 19).unwrap().item.0, 1);
    // IHolidayItem templates are not loaded outside of their holidays.
    let missing = run(&mut l, "give", &["2.", "56."]).1;
    assert!(missing.ends_with("Could not add Snowball. Inventory is full or the item is not defined."), "{missing}");
    let missing = run(&mut l, "removeitem", &["2.", "56."]).1;
    assert!(missing.ends_with("The given key 'Snowball' was not present in the dictionary."), "{missing}");
    assert!(run(&mut l, "removeitem", &["2.", "1."]).0);
    assert_eq!(l.world.get::<Inventory>(b, 19).unwrap().item.1, 0);
    assert_eq!(l.world.inventory(b).unwrap().items.len(), 1);
    assert!(run(&mut l, "scalechange", &["2.", "1", "1.2", "1"]).0);
    assert_eq!(l.server.identity(b).unwrap().scale, [1., 1.2, 1.]);
    assert_ne!(l.server.identity(a).unwrap().scale, [1., 1.2, 1.]);
    assert!(!run(&mut l, "setgravity", &["2.", "1", "NaN", "2"]).0);
    assert!(run(&mut l, "ridlist", &[]).1.contains("LczClassDSpawn"));
    assert!(run(&mut l, "roomtp", &["LczClassDSpawn"]).0);
    assert!(!run(&mut l, "roomtp", &["Unnamed"]).0);
    assert!(run(&mut l, "bring", &["2."]).0);
    assert_eq!(
        l.server.identity(b).unwrap().position,
        l.server.identity(a).unwrap().position
    );
}

#[tokio::test]
async fn srvcfg_only_shows_endpoint_with_either_server_permission() {
    let mut l = Lobby::new(1, Default::default()).await;
    let id = l.players[0];
    l.server.cfg.bind_address = ([127, 0, 0, 2], 7778).into();
    for bits in [0, 1 << 16, 1 << 18] {
        let session = l.world.sessions.get_mut(&id).unwrap();
        session.permissions = bits;
        session.bypass_bans = false;
        let text = l.world.shared_command(&mut l.server, Some(id), "srvcfg", &[], true).unwrap().unwrap();
        assert_eq!(text.contains("Current Server IP: 127.0.0.2\nServer port: 7778"), bits != 0);
        assert_eq!(text.contains("Map seed:"), bits != 0);
    }
}

#[tokio::test]
async fn give_tops_up_the_ammo_reserve() {
    use crate::{inventory::{template, ItemType}, round::CommandSender};
    let mut l = Lobby::new(2, Default::default()).await;
    let [a, b] = [l.players[0], l.players[1]];
    l.set_role(b, Role::ClassD);
    l.world.sessions.get_mut(&a).unwrap().permissions = u32::MAX as u64;
    let run = |l: &mut Lobby, name: &str, args: &[&str]| {
        l.world
            .player_command(&mut l.server, CommandSender::Player(a), name, args)
            .unwrap()
    };
    // Eight items fill the inventory; ammo ignores the limit.
    assert!(run(&mut l, "strip", &["2."]).0);
    assert!(run(&mut l, "give", &["2.", "35.35.35.35.35.35.35.35"]).0);
    let ammo = [
        ItemType::Ammo9x19,
        ItemType::Ammo556x45,
        ItemType::Ammo762x39,
        ItemType::Ammo12gauge,
        ItemType::Ammo44cal,
    ];
    for kind in ammo {
        let saved = template(kind).unwrap().ammo.as_ref().unwrap().saved;
        assert!(saved > 0);
        let before = l.world.inventory(b).unwrap().cur_ammo(kind);
        let give = format!("{0}.{0}", kind as i32);
        assert_eq!(
            run(&mut l, "give", &["2.", &give]),
            (true, "Done! The request affected 1 player!".into())
        );
        let inv = l.world.inventory(b).unwrap();
        assert_eq!(inv.cur_ammo(kind), before + 2 * saved, "{kind:?}");
        assert_eq!(inv.items.len(), 8);
        assert!(inv.send_ammo);
        // RemoveItem takes the same amount back.
        assert!(run(&mut l, "removeitem", &["2.", &format!("{}", kind as i32)]).0);
        assert_eq!(l.world.inventory(b).unwrap().cur_ammo(kind), before + saved);
    }
}
