//! CommandSystem.Commands.RemoteAdmin.Doors: BaseDoorCommand (open, close,
//! lock, unlock, destroy, repair), DoorTPCommand and DoorsListCommand.
use super::{damage, lock, Kind};
use crate::{
    state::{NicknameSync, ReferenceHub},
    World,
};
use rapier3d::prelude::*;
use sl_core::Server;

/// PlayerPermissions.FacilityManagement and PlayersManagement.
const FACILITY_MANAGEMENT: (u64, &str) = (1 << 13, "FacilityManagement");
const PLAYERS_MANAGEMENT: (u64, &str) = (1 << 14, "PlayersManagement");
/// DoorTPCommand.WallDetectionRadius.
const WALL_DETECTION_RADIUS: f32 = 0.35;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Open,
    Close,
    Lock,
    Unlock,
    Destroy,
    Repair,
}
impl Op {
    fn parse(command: &str) -> Option<Self> {
        Some(match command.to_ascii_lowercase().as_str() {
            "open" | "opendoor" | "o" => Op::Open,
            "close" | "closedoor" | "c" => Op::Close,
            "lock" | "lockdoor" | "l" => Op::Lock,
            "unlock" | "unlockdoor" | "ul" => Op::Unlock,
            "destroy" | "destroydoor" => Op::Destroy,
            "repair" | "repairdoor" => Op::Repair,
            _ => return None,
        })
    }
    /// BaseDoorCommand.AllowNonDamageableTargets.
    fn allow_non_damageable(self) -> bool {
        !matches!(self, Op::Destroy | Op::Repair)
    }
}

type Reply = (bool, String);

/// CommandSender.CheckPermission.
fn check_permission(permissions: u64, perm: (u64, &str)) -> Result<(), Reply> {
    if permissions & perm.0 != 0 {
        return Ok(());
    }
    Err((
        false,
        format!(
            "You don't have permissions to execute this command.\nRequired permission: {}",
            perm.1
        ),
    ))
}

impl World {
    /// The response to a door command of a player or the server console, if
    /// `tokens` is one.
    pub(crate) fn door_command(
        &mut self,
        srv: &mut Server,
        n: Option<u32>,
        tokens: &[&str],
    ) -> Option<Reply> {
        let (&command, args) = tokens.split_first()?;
        let permissions = self.sender_permissions(n);
        let lower = command.to_ascii_lowercase();
        let reply = if let Some(op) = Op::parse(command) {
            check_permission(permissions, FACILITY_MANAGEMENT)
                .map(|()| self.base_door_command(srv, command, op, args))
        } else if matches!(lower.as_str(), "doortp" | "dtp" | "doorteleport") {
            check_permission(permissions, PLAYERS_MANAGEMENT)
                .map(|()| self.door_tp_command(srv, command, args))
        } else if matches!(lower.as_str(), "doorslist" | "doors" | "dl") {
            check_permission(permissions, FACILITY_MANAGEMENT).map(|()| self.doors_list_command())
        } else {
            return None;
        };
        Some(reply.unwrap_or_else(|e| e))
    }

    /// BaseDoorCommand.Execute.
    fn base_door_command(&mut self, srv: &mut Server, command: &str, op: Op, args: &[&str]) -> Reply {
        let Some(&first) = args.first() else {
            return (
                false,
                format!("To execute this command provide at least 1 argument!\nUsage: {command} [Door Name] "),
            );
        };
        if first.is_empty() {
            return (false, "Please specify a door first.".into());
        }
        let text = first.to_uppercase();
        let source: Vec<&str> = text.split('.').collect();
        let mut affected = String::new();
        if matches!(text.as_str(), "*" | "!*" | "**") {
            affected = format!(", {text}");
        }
        let mut found = false;
        for i in 0..self.doors.len() {
            let d = &self.doors.list[i];
            if d.ignore_remote_admin() {
                continue;
            }
            let name = d.name();
            let mut label = None;
            match text.as_str() {
                "*" if name.is_none() => continue,
                "!*" if name.is_some() || d.cfg.tagged_parent => continue,
                "*" | "!*" | "**" => {}
                _ => {
                    let Some(name) = name.filter(|name| {
                        source
                            .iter()
                            .any(|s| s.to_lowercase() == name.to_lowercase())
                    }) else {
                        continue;
                    };
                    label = Some(name);
                }
            }
            if op.allow_non_damageable() || d.damageable() {
                self.door_command_target(srv, op, i);
                if let Some(label) = label.filter(|l| !l.is_empty()) {
                    affected += ", ";
                    affected += label;
                }
                found = true;
            }
        }
        if found {
            (
                true,
                format!("Affected the following door(s): {}", &affected[2..]),
            )
        } else {
            (
                false,
                format!(
                    "Can't find any door(s) using \"{}\".",
                    text.replace('.', ", ")
                ),
            )
        }
    }

    /// BaseDoorCommand.OnTargetFound overrides.
    fn door_command_target(&mut self, srv: &mut Server, op: Op, i: usize) {
        match op {
            Op::Open => self.door_set_target(i, true),
            Op::Close => self.door_set_target(i, false),
            Op::Lock => self.door_change_lock(i, lock::ADMIN_COMMAND, true),
            Op::Unlock => self.door_change_lock(i, lock::ADMIN_COMMAND, false),
            Op::Destroy => {
                self.damage_door(srv, i, 65535., damage::SERVER_COMMAND, None);
            }
            Op::Repair => {
                self.repair_door(srv, i);
            }
        }
    }

    /// DoorTPCommand.Execute.
    fn door_tp_command(&mut self, srv: &mut Server, command: &str, args: &[&str]) -> Reply {
        if args.len() < 2 {
            return (
                false,
                format!("To execute this command provide at least 2 arguments!\nUsage: {command} [PlayerIDs/PlayerNames] [Door Name]  [Door name]"),
            );
        }
        let players: Vec<_> = self
            .sessions
            .keys()
            .filter_map(|&net| {
                Some((
                    net,
                    self.get::<ReferenceHub>(net, 16)?.id.0,
                    self.get::<NicknameSync>(net, 3)?
                        .nick
                        .0
                        .as_deref()
                        .unwrap_or_default(),
                ))
            })
            .collect();
        let (targets, rest) = crate::join::ban_arguments(args, &players);
        let Some(door) = rest.first().filter(|r| !r.is_empty()) else {
            return (false, "Invalid door name provided.".into());
        };
        let text = door.split('.').next().unwrap_or_default().to_uppercase();
        let Some(i) = self.doors.named(&text) else {
            return (false, format!("Can't find door {text}."));
        };
        let position = self.ensure_position_safety(i);
        let mut count = 0;
        for target in targets {
            if self.override_position(srv, target, position) {
                count += 1;
            }
        }
        (
            true,
            format!(
                "Done! The request affected {count} player{}",
                if count == 1 { "!" } else { "s!" }
            ),
        )
    }

    /// DoorTPCommand.EnsurePositionSafety.
    pub(crate) fn ensure_position_safety(&self, i: usize) -> [f32; 3] {
        let d = &self.doors.list[i];
        let step = d.forward * WALL_DETECTION_RADIUS;
        let mut p = d.position + Vector::y();
        // Bounded: Unity would loop forever inside a solid volume.
        for _ in 0..1000 {
            if !self
                .layout
                .scene
                .check_sphere(p.into(), WALL_DETECTION_RADIUS)
            {
                break;
            }
            p += step;
        }
        p.into()
    }

    /// DoorsListCommand.Execute.
    fn doors_list_command(&self) -> Reply {
        let mut list: Vec<String> = self
            .doors
            .list
            .iter()
            .filter_map(|d| {
                let name = d.name().filter(|name| !name.is_empty())?;
                let state = if d.vars.target {
                    "<color=green>OPENED</color>"
                } else {
                    "<color=orange>CLOSED</color>"
                };
                let locked = if d.vars.locks > 0 {
                    " <color=red>[LOCKED]</color>"
                } else {
                    ""
                };
                let card = (d.kind.basic() || d.kind == Kind::Checkpoint) && d.policy.required > 0;
                let card = if card {
                    " <color=blue>[CARD REQUIRED]</color>"
                } else {
                    ""
                };
                Some(format!("{name} - {state}{locked}{card}"))
            })
            .collect();
        // The culture comparer weighs letters and digits before punctuation.
        let key = |s: &String| -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
        list.sort_by_cached_key(|s| (key(s), s.clone()));
        (
            true,
            format!("List of named doors in the facility:\n{}", list.join("\n")),
        )
    }
}
