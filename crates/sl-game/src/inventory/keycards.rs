//! KeycardDetailSynchronizer. The first item or pickup for a serial owns its
//! details for the round, including after it is dropped or changes hands.
use super::{AddReason, ItemType, World};
use crate::{
    layout::doors::permissions::keycard_levels,
    state::{NicknameSync, PlayerAuthenticationManager},
};
use rand::seq::SliceRandom;
use serde::Deserialize;
use sl_core::{ConnId, Server, RELIABLE};
use sl_mirror::{message_id, NetworkWriter};
use std::{collections::HashMap, sync::OnceLock};

const MESSAGE: &str = "InventorySystem.Items.Keycards.KeycardDetailSynchronizer+DetailsSyncMsg";

#[derive(Deserialize)]
struct Assets {
    cards: HashMap<i32, Card>,
    words: HashMap<u32, Vec<String>>,
}
#[derive(Deserialize)]
struct Card {
    custom: bool,
    details: Vec<Detail>,
}
#[derive(Deserialize)]
#[serde(tag = "kind")]
enum Detail {
    Nametag {
        people: u32,
        machine: u32,
        fallback: Option<u32>,
        roles: Vec<(Vec<i32>, Option<u32>)>,
    },
    SerialNumber {
        length: u32,
        suffix: u32,
    },
    CustomItemName,
    CustomLabel,
    CustomPerms,
    CustomRank {
        count: u32,
    },
    CustomSerialNumber,
    CustomTint,
    CustomWear,
    PredefinedRank,
    PredefinedPerms,
    PredefinedTint,
    PredefinedWear,
    TranslatedLabel,
}
fn assets() -> &'static Assets {
    static DATA: OnceLock<Assets> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../data/keycards.json")).unwrap()
    })
}

#[derive(Default)]
pub(super) struct Database {
    messages: Vec<Vec<u8>>,
    permissions: HashMap<u16, u16>,
    duplicates: HashMap<u64, u32>,
    words: HashMap<u32, (Vec<usize>, usize)>,
    custom: Custom,
}
#[derive(Default, Clone)]
struct Custom {
    name: Option<String>,
    label: Option<String>,
    holder: Option<String>,
    serial: Option<String>,
    label_color: [u8; 4],
    tint: [u8; 4],
    perms: u16,
    color: Option<[u8; 4]>,
    rank: u32,
    wear: u8,
}

fn number(user: &str, synced: &str, length: u32) -> u64 {
    match user {
        "jamie@northwood" => 1,
        "hubert@northwood" => 77_777_777_777_777_777,
        _ => {
            synced.encode_utf16().fold(1128889u64, |n, c| {
                let c = i32::from(c);
                n.wrapping_mul(571).wrapping_add(c.wrapping_mul(c) as u64)
            }) % 10u64.pow(length)
        }
    }
}

impl Database {
    fn word(&mut self, id: u32) -> &'static str {
        let words = &assets().words[&id];
        let (order, next) = self.words.entry(id).or_insert_with(|| {
            let mut order: Vec<_> = (0..words.len()).collect();
            order.shuffle(&mut rand::thread_rng());
            (order, 0)
        });
        let word = &words[order[*next]];
        *next = (*next + 1) % order.len();
        word
    }
}

impl World {
    pub(crate) fn custom_permissions(&self, serial: u16) -> u16 {
        self.inventory
            .cards
            .permissions
            .get(&serial)
            .copied()
            .unwrap_or(0)
    }
    pub(crate) fn send_keycards(&self, srv: &mut Server, c: ConnId) {
        for msg in &self.inventory.cards.messages {
            srv.send_bytes(c, msg, RELIABLE);
        }
    }
    pub(super) fn process_card(
        &mut self,
        srv: &mut Server,
        kind: ItemType,
        serial: u16,
        owner: Option<u32>,
        position: Option<[f32; 3]>,
    ) {
        use Detail::*;
        let Some(card) = assets().cards.get(&(kind as i32)) else {
            return;
        };
        if self.inventory.cards.permissions.contains_key(&serial) {
            return;
        }
        let mut payload = NetworkWriter::new();
        let custom = self.inventory.cards.custom.clone();
        for detail in &card.details {
            match detail {
                Nametag {
                    people,
                    machine,
                    fallback,
                    roles,
                } => {
                    if card.custom
                        && (owner.is_some()
                            || custom.holder.as_ref().is_some_and(|s| !s.is_empty()))
                    {
                        payload.write_string(custom.holder.as_deref()).unwrap();
                        continue;
                    }
                    if position
                        .and_then(|p| self.layout.room_at(p))
                        .is_some_and(|i| {
                            Some(self.layout.room_info(i).1) == self.layout.room_position(10)
                        })
                    {
                        payload
                            .write_string(Some(self.inventory.cards.word(*machine)))
                            .unwrap();
                        continue;
                    }
                    let role = owner
                        .and_then(|n| self.current_role(n))
                        .map_or(-1, |r| r.role as i32);
                    let name = if let Some(n) = owner {
                        self.get::<NicknameSync>(n, 3)
                            .and_then(|s| {
                                s.display
                                    .0
                                    .as_deref()
                                    .filter(|s| !s.is_empty())
                                    .or(s.nick.0.as_deref())
                            })
                            .unwrap_or_default()
                    } else {
                        self.inventory.cards.word(*people)
                    };
                    let prefix = roles
                        .iter()
                        .find(|(r, _)| r.contains(&role))
                        .map_or(*fallback, |r| r.1);
                    if let Some(id) = prefix {
                        let prefix = assets().words[&id].choose(&mut rand::thread_rng()).unwrap();
                        payload
                            .write_string(Some(&format!("{prefix} {name}")))
                            .unwrap();
                    } else {
                        payload.write_string(Some(name)).unwrap();
                    }
                }
                SerialNumber { length, suffix } => {
                    let value = if let Some(n) = owner {
                        let user = self
                            .sessions
                            .get(&n)
                            .and_then(|s| s.user.as_deref())
                            .unwrap_or_default();
                        let synced = self
                            .get::<PlayerAuthenticationManager>(n, 7)
                            .and_then(|s| s.user_id.0.as_deref())
                            .unwrap_or_default();
                        number(user, synced, *length)
                    } else {
                        (rand::random::<f64>() * 18446744073709551616.) as u64
                    };
                    let count = self.inventory.cards.duplicates.entry(value).or_default();
                    payload.write_u64(value);
                    payload.write_u8((*count % 10u32.pow(*suffix)) as u8);
                    *count += 1;
                }
                CustomItemName => payload.write_string(custom.name.as_deref()).unwrap(),
                CustomSerialNumber => payload.write_string(custom.serial.as_deref()).unwrap(),
                CustomPerms => {
                    payload.write_u16(custom.perms);
                    payload.write_bool(custom.color.is_some());
                    if let Some(color) = custom.color {
                        payload.write_bytes(&color);
                    }
                }
                CustomRank { count } => payload.write_u8((custom.rank % count) as u8),
                CustomTint => payload.write_bytes(&custom.tint),
                CustomWear => payload.write_u8(custom.wear),
                CustomLabel => {
                    payload.write_string(custom.label.as_deref()).unwrap();
                    payload.write_bytes(&custom.label_color);
                }
                PredefinedRank | PredefinedPerms | PredefinedTint | PredefinedWear
                | TranslatedLabel => {}
            }
        }
        let mut w = NetworkWriter::new();
        w.write_u16(message_id(MESSAGE));
        w.write_u16(serial);
        w.write_array_segment(payload.as_slice()).unwrap();
        self.inventory
            .cards
            .permissions
            .insert(serial, if card.custom { custom.perms } else { 0 });
        self.inventory.cards.messages.push(w.as_slice().to_vec());
        for c in srv.connections().map(|c| c.id).collect::<Vec<_>>() {
            srv.send_bytes(c, w.as_slice(), RELIABLE);
        }
    }

    pub(crate) fn custom_keycard(
        &mut self,
        srv: &mut Server,
        targets: &[u32],
        args: &[String],
    ) -> Result<usize, String> {
        let kinds = || {
            ItemType::ALL
                .iter()
                .copied()
                .filter(|k| assets().cards.get(&(*k as i32)).is_some_and(|c| c.custom))
        };
        let kind = kinds()
            .find(|k| {
                args.first().is_some_and(|s| {
                    format!("{k:?}").eq_ignore_ascii_case(s) || s.parse::<i32>() == Ok(*k as i32)
                })
            })
            .ok_or_else(|| {
                format!(
                    "Please choose one of the following options as your second argument: {}.",
                    kinds()
                        .map(|k| format!("{k:?}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            })?;
        let card = &assets().cards[&(kind as i32)];
        let usage: Vec<_> = card.details.iter().flat_map(Detail::arguments).collect();
        if args.len() <= usage.len() {
            return Err(format!(
                "{kind:?} requires: \n- {}",
                usage.into_iter().copied().collect::<Vec<_>>().join("\n- ")
            ));
        }
        let mut args = args[1..].iter().map(String::as_str);
        let mut custom = self.inventory.cards.custom.clone();
        for detail in &card.details {
            use Detail::*;
            let mut next = || args.next().unwrap();
            let label = |text: &str| {
                Some(String::from_utf16_lossy(
                    &text
                        .replace('_', " ")
                        .encode_utf16()
                        .take(100)
                        .collect::<Vec<_>>(),
                ))
            };
            let parse = |s: &str| s.parse::<i32>().map_err(|_| format!("Invalid number: {s}"));
            match detail {
                CustomItemName => custom.name = label(next()),
                Nametag { .. } => custom.holder = label(next()),
                CustomLabel => {
                    custom.label = label(next());
                    custom.label_color = color(next()).unwrap_or([255; 4]);
                }
                CustomPerms => {
                    custom.perms = keycard_levels(parse(next())?, parse(next())?, parse(next())?);
                    custom.color = color(next());
                }
                CustomSerialNumber => {
                    let serial = next();
                    if serial.len() > 800 {
                        return Err("Serial number too long.".into());
                    }
                    custom.serial = Some(serial.into());
                }
                CustomTint => custom.tint = color(next()).unwrap_or([255; 4]),
                CustomRank { .. } => custom.rank = parse(next())?.unsigned_abs(),
                CustomWear => custom.wear = next().parse().map_err(|_| "Invalid wear level.")?,
                _ => {}
            }
        }
        self.inventory.cards.custom = custom;
        let failures = targets
            .iter()
            .filter(|&&id| {
                self.server_add_item_reason(srv, id, kind, AddReason::AdminCommand, 0)
                    .is_none()
            })
            .count();
        if failures != 0 {
            return Err(format!("Failed to execute the command! Failures: {failures}\nLast error log:\nCould not add {kind:?}. Inventory is full or the item is not defined."));
        }
        Ok(targets.len())
    }
}

impl Detail {
    fn arguments(&self) -> &'static [&'static str] {
        use Detail::*;
        match self {
            CustomItemName => &["Inventory item name (use '_' instead of spaces)"],
            CustomPerms => &[
                "Containment level (0-3)",
                "Armory level (0-3)",
                "Admin level (0-3)",
                "Permission color (hex, name, or 'default')",
            ],
            CustomTint => &["Primary tint color (hex or name)"],
            CustomLabel => &[
                "Label (use '_' instead of spaces)",
                "Label text color (hex or name)",
            ],
            Nametag { .. } => &["Card holder name (use '_' instead of spaces)"],
            CustomSerialNumber => &["Serial number"],
            CustomRank { .. } => &["Rank detail option (index)"],
            CustomWear => &["Wear level (index)"],
            _ => &[],
        }
    }
}

fn color(s: &str) -> Option<[u8; 4]> {
    let rgb: u32 = match s {
        "red" => 0xff0000,
        "cyan" | "aqua" => 0x00ffff,
        "blue" => 0x0000ff,
        "darkblue" => 0x00008b,
        "lightblue" => 0xadd8e6,
        "purple" => 0x800080,
        "yellow" => 0xffff00,
        "lime" => 0x00ff00,
        "fuchsia" | "magenta" => 0xff00ff,
        "white" => 0xffffff,
        "silver" => 0xc0c0c0,
        "gray" | "grey" => 0x808080,
        "black" => 0,
        "orange" => 0xffa500,
        "brown" => 0xa52a2a,
        "maroon" => 0x800000,
        "green" => 0x008000,
        "olive" => 0x808000,
        "navy" => 0x000080,
        "teal" => 0x008080,
        _ => {
            let hex = s.strip_prefix('#').unwrap_or(s);
            let mut rgba = [255; 4];
            for (i, byte) in rgba
                .iter_mut()
                .enumerate()
                .take(if hex.len() >= 8 { 4 } else { 3 })
            {
                *byte = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
            }
            return Some(rgba);
        }
    };
    Some(((rgb << 8) | 255).to_be_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId as Role, state::Text, test_support::Lobby, Game};
    #[tokio::test]
    async fn creation_broadcasts_once_and_join_replays_even_empty_details() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = [l.players[0], l.players[1]];
        l.set_role(a, Role::ClassD);
        l.world.edit::<NicknameSync>(a, 3, 8).nick = Text(Some("Ada".into()));
        l.drain();
        let s = l
            .world
            .server_add_item(&mut l.server, a, ItemType::KeycardScientist)
            .unwrap();
        l.world
            .server_add_item(&mut l.server, a, ItemType::KeycardO5)
            .unwrap();
        let messages = l.outgoing(a, MESSAGE);
        assert_eq!(messages, l.outgoing(b, MESSAGE));
        assert_eq!(messages.len(), 2);
        assert_eq!(&messages[0][2..4], &s.to_le_bytes());
        assert_eq!(&messages[0][4..], b"\x09\0\0\0\x08\0Dr. Ada");
        assert_eq!(&messages[1][4..], &[0; 4]);
        l.world.server_drop_item(&mut l.server, a, s).unwrap();
        assert!(l.outgoing(b, MESSAGE).is_empty());
        l.server
            .on_transport_connected(2, "127.0.0.1:2222".parse().unwrap(), &mut l.world);
        l.world.on_add_player(&mut l.server, 3);
        assert_eq!(
            messages,
            crate::movement::tests::outgoing(&mut l.server, 3, MESSAGE)
        );
        l.world.reset_round();
        assert!(l.world.inventory.cards.messages.is_empty());
    }
    #[tokio::test]
    async fn serial_suffix_and_custom_permissions_follow_prefab_order() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.drain();
        for _ in 0..2 {
            l.world
                .server_add_item(&mut l.server, a, ItemType::KeycardMTFPrivate)
                .unwrap();
        }
        let messages = l.outgoing(a, MESSAGE);
        assert_eq!(messages[0].last(), Some(&0));
        assert_eq!(messages[1].last(), Some(&1));
        let args = "KeycardCustomTaskForce Foo_Bar 3 3 3 default #11223344 Doc 123 -5"
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        l.world.custom_keycard(&mut l.server, &[a], &args).unwrap();
        let msg = &l.outgoing(a, MESSAGE)[0];
        assert_eq!(
            &msg[8..],
            b"\x08\0Foo Bar\xff\x03\0\x11\x22\x33\x44\x04\0Doc\x04\x00123\x01"
        );
        assert_eq!(
            l.world
                .custom_permissions(u16::from_le_bytes([msg[2], msg[3]])),
            0x3ff
        );
    }
}
