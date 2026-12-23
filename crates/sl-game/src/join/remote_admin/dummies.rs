//! CommandSystem.Commands.RemoteAdmin.Dummies: `dummies` (alias `dummy`).
use super::{commands::require, *};

/// PlayerPermissions.FacilityManagement.
const FACILITY_MANAGEMENT: usize = 13;
const PARENT_USAGE: &str = "Please specify a valid subcommand (spawn/destroy/follow/action).";

fn affected(count: usize) -> String {
    format!(
        "Done! The request affected {count} dumm{}",
        if count == 1 { "y!" } else { "ies!" }
    )
}

impl World {
    pub(super) fn dummies_command(
        &mut self,
        srv: &mut Server,
        sender: Option<u32>,
        bits: u64,
        args: &[&str],
    ) -> Result<String, String> {
        let Some((sub, rest)) = args.split_first() else {
            return Err(PARENT_USAGE.into());
        };
        let sub = sub.to_ascii_lowercase();
        match sub.as_str() {
            "spawn" | "s" | "create" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                let name = if rest.is_empty() {
                    "Dummy".to_owned()
                } else {
                    rest.join(" ")
                };
                self.spawn_dummy(srv, &name);
                tracing::info!("Remote Admin has spawned a dummy with the nickname {name}.");
                Ok("A dummy has been spawned.".into())
            }
            "destroy" | "d" | "kill" | "remove" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                let Some(first) = rest.first() else {
                    return Err("You must specify a dummy to destroy.".into());
                };
                if first.eq_ignore_ascii_case("all") {
                    self.destroy_all_dummies(srv);
                    return Ok("All dummies have been destroyed.".into());
                }
                let (targets, _) = self.ra_targets(rest);
                let count = targets
                    .into_iter()
                    .filter(|&id| self.destroy_dummy(srv, id))
                    .count();
                Ok(affected(count))
            }
            // Not a stock subcommand: shorthand for `destroy all`.
            "destroyall" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                self.destroy_all_dummies(srv);
                Ok("All dummies have been destroyed.".into())
            }
            // Not a stock subcommand: lists the dummies with their player ids.
            "list" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                let ids = self.dummy_ids();
                let mut out = format!("List of dummies ({}):", ids.len());
                for id in ids {
                    if let Some(player) = self.player_id(id) {
                        write!(out, "\n- {} [{player}]", self.ra_nick(id).combined()).unwrap();
                    }
                }
                Ok(out)
            }
            "follow" | "f" | "trail" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                let Some(player) = sender else {
                    return Err("This command can only be executed by a physical player.".into());
                };
                if rest.is_empty() {
                    return Err("You must specify a dummy to follow.".into());
                }
                let (targets, _) = self.ra_targets(rest);
                let mut count = 0;
                for id in targets {
                    if self.is_dummy(id) {
                        self.toggle_follow(id, player);
                        count += 1;
                    }
                }
                Ok(affected(count))
            }
            "action" => {
                require(bits, &[FACILITY_MANAGEMENT])?;
                if rest.len() < 3 {
                    return Err("You must specify all arguments! (target, module, action)".into());
                }
                let (targets, _) = self.ra_targets(rest);
                let mut count = 0;
                for id in targets {
                    if self.is_dummy(id) {
                        count += self.request_dummy_action(srv, id, rest[1], rest[2]);
                    }
                }
                let end = if count == 1 { "y!" } else { "ies!" };
                Ok(format!("Action requested on {count} dumm{end}"))
            }
            _ => Err(PARENT_USAGE.into()),
        }
    }
}
