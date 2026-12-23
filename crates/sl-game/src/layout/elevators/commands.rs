//! RemoteAdmin ElevatorCommand and the per-level admin lock.
use super::{DoorState, World};
use crate::{
    layout::doors::lock::ADMIN_COMMAND,
    round::CommandSender,
    state::{NicknameSync, ReferenceHub},
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use std::fmt::Write;

const GROUPS: [&str; 20] = [
    "GateA01",
    "GateB",
    "LczA01",
    "LczA02",
    "LczB01",
    "LczB02",
    "Nuke01",
    "Scp049",
    "Nuke02",
    "ServerRoom",
    "GateA02",
    "Scp914",
    "LczC01",
    "LczC02",
    "SzMiniwaveSpawn01",
    "SzMiniwaveSpawn02",
    "SzMiniwaveSpawn03",
    "SzMiniwaveSpawn04",
    "SzMiniwaveSpawn05",
    "Scp953",
];
use crate::layout::rooms::ROOMS;

fn group_id(txt: &str) -> Option<usize> {
    txt.parse()
        .ok()
        .filter(|&i| i < GROUPS.len())
        .or_else(|| GROUPS.iter().position(|g| g.eq_ignore_ascii_case(txt)))
}

#[derive(Clone, Copy)]
enum Action {
    Send(Option<usize>),
    Lock(bool, Option<usize>),
    Dynamic,
}

impl World {
    pub(crate) fn elevator_command(
        &mut self,
        srv: &mut Server,
        sender: CommandSender,
        args: &[&str],
    ) -> (bool, String) {
        let kind = args
            .first()
            .copied()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let args = args.get(1..).unwrap_or_default();
        let teleport = matches!(kind.as_str(), "teleport" | "t" | "tp" | "goto" | "tele");
        if let CommandSender::Player(id) = sender {
            let (bit, permission) = if teleport {
                (0x4000, "PlayersManagement")
            } else {
                (0x2000, "FacilityManagement")
            };
            if !self
                .sessions
                .get(&id)
                .is_some_and(|s| s.permissions & bit != 0)
            {
                return (false,format!("You don't have permissions to execute this command.\nRequired permission: {permission}"));
            }
        }
        if teleport {
            return self.elevator_teleport(srv, args);
        }
        let second = args.get(1).map(|s| s.to_ascii_lowercase());
        let level = second
            .as_deref()
            .and_then(|s| s.parse::<i32>().ok())
            .and_then(|v| usize::try_from(v).ok());
        let action=match kind.as_str() {
            "list"|"ls"|"lst"|"elevators"|"lifts"|"els"|"elevs" => {
                let detailed=args.first().is_some_and(|s|matches!(s.to_ascii_lowercase().as_str(),"detailed"|"d"|"det"));
                return (true,self.list_elevators(detailed));
            }
            "send"|"s"|"snd" => {
                if !(1..=2).contains(&args.len()) {return (false,"Syntax error: elevator send <Elevator ID / \"all\"> [level]".into());}
                if args.len()==2 && level.is_none() {return (false,"Level must be a nonnegative integer.".into());}
                Action::Send(level)
            }
            "lock"|"l"|"lck"|"unlock"|"u"|"ul"|"ulck" => {
                let lock=kind.starts_with('l');
                if lock && args.len()==2 && matches!(second.as_deref(),Some("dynamic"|"d")) {
                    Action::Dynamic
                } else if args.len()==1 || (args.len()==2 && level.is_some()) {
                    Action::Lock(lock,level)
                } else {
                    return (false,if lock {"Syntax error: elevator lock <Elevator ID / \"all\"> <level / \"dynamic\" (optional)>"} else {"Syntax error: elevator unlock <Elevator ID / \"all\"> <level (optional)>"}.into());
                }
            }
            _ => return (false,"Please specify a valid subcommand!\n- elevator list [\"detailed\"]\n- elevator lock <Elevator ID / \"all\"> <level / \"dynamic\" (optional)>\n- elevator send <Elevator ID / \"all\"> [level ID]\n- elevator teleport <Elevator ID> <Target Players> [\"inside\"/level ID/\"outside\"]\n- elevator unlock <Elevator ID / \"all\"> <level (optional)>\n".into())
        };
        let id = args[0];
        if id == "*" || id.eq_ignore_ascii_case("all") {
            // ElevatorSendCommand deliberately ignores a supplied level for "all".
            let action = if matches!(action, Action::Send(_)) {
                Action::Send(None)
            } else {
                action
            };
            let mut success = true;
            let mut response = String::new();
            for group in 0..GROUPS.len() {
                let (ok, message) = self.run_elevator_action(group, action);
                success &= ok;
                writeln!(response, "{message}").unwrap();
            }
            (success, response)
        } else if let Some(group) = group_id(id) {
            self.run_elevator_action(group, action)
        } else {
            (false, format!("Elevator \"{id}\" not found."))
        }
    }

    fn run_elevator_action(&mut self, group: usize, action: Action) -> (bool, String) {
        let name = GROUPS[group];
        let failed = || {
            (
                false,
                format!("Could not update lock status for elevator \"{name}\"."),
            )
        };
        let Some(index) = self
            .layout
            .elevators
            .iter()
            .position(|c| c.group == group as i32)
        else {
            return if matches!(action, Action::Send(_)) {
                (
                    false,
                    format!("No doors for \"{name}\" could not be found in the Facility."),
                )
            } else {
                failed()
            };
        };
        let c = &self.layout.elevators[index];
        match action {
            Action::Send(level) => {
                let level = level.unwrap_or((c.to + 1) % c.stops.len());
                if level >= c.stops.len() {
                    return (
                        false,
                        format!("Elevator \"{name}\" does not have a level {level}."),
                    );
                }
                self.queue_destination(index, level);
                return (
                    true,
                    format!("Elevator \"{name}\" has been sent to level {level}."),
                );
            }
            Action::Dynamic => {
                if c.dynamic_lock {
                    return failed();
                }
                self.layout.elevators[index].dynamic_lock = true;
                self.update_dynamic_lock(index);
            }
            Action::Lock(lock, level) => {
                if level.is_some_and(|n| n >= c.stops.len()) {
                    return failed();
                }
                let unchanged =
                    level.is_some_and(|n| (c.stops[n].locks & ADMIN_COMMAND != 0) == lock);
                if !unchanged {
                    if c.dynamic_lock {
                        self.layout.elevators[index].dynamic_lock = false;
                        self.update_dynamic_lock(index);
                    }
                    if let Some(n) = level {
                        self.lock_lift_stop(index, n, ADMIN_COMMAND, lock);
                    } else {
                        self.lock_elevators(&[group as i32], ADMIN_COMMAND, lock);
                    }
                }
            }
        }
        let state = if matches!(action, Action::Lock(false, _)) {
            "unlocked"
        } else {
            "locked"
        };
        (true, format!("Elevator \"{name}\" has been {state}."))
    }

    fn list_elevators(&self, detailed: bool) -> String {
        let mut response = String::from("Detected the following elevators:");
        for (group, name) in GROUPS.iter().enumerate() {
            write!(response, "\n- Elevator \"{name}\" ").unwrap();
            let Some(c) = self
                .layout
                .elevators
                .iter()
                .find(|c| c.group == group as i32)
            else {
                response.push_str("does not exist.");
                continue;
            };
            write!(response, "has {} levels. Currently ", c.stops.len()).unwrap();
            if let Some(i) = c.stops.iter().position(|s| {
                self.get::<DoorState>(s.net, s.component)
                    .is_some_and(|d| d.0[0] != 0)
            }) {
                write!(response, "at level {i}").unwrap();
            } else {
                response.push_str("in transit");
            }
            let all = c.stops.iter().fold(u16::MAX, |v, s| v & s.locks);
            let any = c.stops.iter().fold(0, |v, s| v | s.locks);
            let (state, skip) = if c.dynamic_lock {
                (" and dynamic administrative lock is active", false)
            } else if all & ADMIN_COMMAND != 0 {
                (" and administratively locked", true)
            } else if any & ADMIN_COMMAND != 0 {
                (" and PARTIALLY administratively locked", false)
            } else if all != 0 {
                (" and locked", true)
            } else if any != 0 {
                (" and PARTIALLY locked", false)
            } else {
                ("", false)
            };
            write!(response, "{state}.").unwrap();
            if !detailed {
                continue;
            }
            for (i, s) in c.stops.iter().enumerate() {
                let pos = s.door.translation.vector;
                write!(
                    response,
                    "\n-   Level {i} at height {}",
                    pos.y.round_ties_even() as i32
                )
                .unwrap();
                if let Some(&room) = self
                    .layout
                    .room_coords
                    .get(&super::super::room_coords(pos.into()))
                {
                    if let Some(name) = ROOMS.get(self.layout.rooms[room].room.name as usize) {
                        write!(response, " (room: \"{name}\")").unwrap();
                    }
                }
                if !skip && s.locks != 0 {
                    response.push_str(if s.locks & ADMIN_COMMAND != 0 {
                        " (administratively locked)"
                    } else {
                        " (locked)"
                    });
                }
            }
            response.push('\n');
        }
        response
    }

    fn elevator_teleport(&mut self, srv: &mut Server, args: &[&str]) -> (bool, String) {
        if args.len() < 2 {
            return (false,"Syntax error: elevator teleport <Elevator ID> <Target Players> [\"inside\"/level ID/\"outside\"]".into());
        }
        let Some(group) = group_id(args[0]) else {
            return (false, format!("Elevator \"{}\" not found.", args[0]));
        };
        let Some(c) = self
            .layout
            .elevators
            .iter()
            .find(|c| c.group == group as i32)
        else {
            return (
                false,
                format!(
                    "Elevator \"{}\" could not be found in the Facility.",
                    GROUPS[group]
                ),
            );
        };
        let players: Vec<_> = self
            .sessions
            .keys()
            .filter_map(|&id| {
                Some((
                    id,
                    self.get::<ReferenceHub>(id, 16)?.id.0,
                    self.get::<NicknameSync>(id, 3)?
                        .nick
                        .0
                        .as_deref()
                        .unwrap_or_default(),
                ))
            })
            .collect();
        let (targets, rest) = crate::join::ban_arguments(&args[1..], &players);
        if targets.is_empty() {
            return (false, "No players have been selected.".into());
        }
        let level = match rest.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            None | Some("i" | "in" | "ins" | "inside") => None,
            Some("o" | "out" | "outside") => Some(c.to),
            Some(n) => match n.parse::<i32>() {
                Err(_) => return (false, format!("Invalid level ID: {}", rest[0])),
                Ok(value) if value < 0 || value as usize >= c.stops.len() => {
                    return (
                        false,
                        format!("Selected elevator doesn't have level {}.", rest[0]),
                    )
                }
                Ok(value) => Some(value as usize),
            },
        };
        let position = if let Some(level) = level {
            let pose = c.stops[level].door;
            let mut pos = pose.translation.vector + Vector::y();
            for _ in 0..1000 {
                if !self.layout.scene.check_sphere(pos.into(), 0.35) {
                    break;
                }
                pos += pose.rotation * Vector::z() * 0.35;
            }
            pos
        } else {
            c.pose.translation.vector + Vector::y() * 0.8
        };
        let count = targets
            .into_iter()
            .filter(|&id| self.override_position(srv, id, position.into()))
            .count();
        (
            true,
            format!(
                "Done! The request affected {count} player{}",
                if count == 1 { "!" } else { "s!" }
            ),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn dynamic_locks_follow_the_cabin_and_a_queued_return() {
        let mut l = crate::test_support::Lobby::new(
            1,
            sl_config::GameConfig {
                map_seed: 1,
                ..Default::default()
            },
        )
        .await;
        let w = &mut l.world;
        let s = &mut l.server;
        w.spawn_host(s);
        let id = l.players[0];
        assert!(
            !w.elevator_command(s, CommandSender::Player(id), &["lock", "GateA01"])
                .0
        );
        let index = w
            .layout
            .elevators
            .iter()
            .position(|c| c.group == 0)
            .unwrap();
        let start = w.layout.elevators[index].to;
        let end = 1 - start;
        assert!(
            w.elevator_command(s, CommandSender::Console, &["l", "0", "dynamic"])
                .0
        );
        assert!(w
            .list_elevators(true)
            .contains("dynamic administrative lock is active"));
        assert_eq!(w.layout.elevators[index].stops[end].locks & 8, 8);
        assert!(
            w.elevator_command(s, CommandSender::Console, &["send", "gatea01"])
                .0
        );
        assert_eq!(w.layout.elevators[index].to, end);
        assert!(w.elevator_command(s, CommandSender::Console, &["s", "0"]).0);
        assert_eq!(w.layout.elevators[index].queued, Some(start));
        for _ in 0..210 {
            w.update_elevators(s, 0.05);
        }
        let c = &w.layout.elevators[index];
        assert_eq!(c.to, start);
        assert_eq!(c.stops[end].locks & 8, 0);
        assert_eq!(c.stops[start].locks & 8, 8);
        assert!(w.elevator_command(s, CommandSender::Console, &["u", "0"]).0);
        assert!(w.layout.elevators[index]
            .stops
            .iter()
            .all(|stop| stop.locks & 8 == 0));
        assert!(
            !w.elevator_command(s, CommandSender::Console, &["s", "GateA01", "2"])
                .0
        );
        assert!(
            !w.elevator_command(s, CommandSender::Console, &["send", "99999"])
                .0
        );
        assert!(w
            .console_command(s, "/lift list")
            .unwrap()
            .starts_with("LIFT#Detected the following elevators:"));
    }
}
