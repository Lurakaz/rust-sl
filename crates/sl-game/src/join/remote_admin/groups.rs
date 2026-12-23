//! PermissionsManagementCommand: the groups of config_remoteadmin.txt.
use super::{
    commands::{require, Reply},
    *,
};
use sl_config::parse_comma_separated_string;

/// PlayerPermissions.PermissionsManagement.
const MANAGEMENT: usize = 15;
const NO_GROUP: &str = "Group can't be found.";

const HELP: &str = " action

Available actions:
groups - lists all groups
group info <group name> - prints group info
group grant <group name> <permission name> - grants permission to a group
group revoke <group name> <permission name> - revokes permission from a group
group setcolor <group name> <color name> - sets group color
group settag <group name> <tag> - sets group tag
group enablecover <group name> - enables badge cover for group
group disablecover <group name> - disables badge cover for group

users - lists all privileged users
setgroup <UserID> <group name> - sets membership of user (use group name \"-1\" to remove user from group)
reload - reloads permission file

\"< >\" are only used to indicate the arguments, don't put them
More commands will be added in the next versions of the game";

fn at_least(name: &str, count: usize, usage: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("To execute this command provide at least {count} argument{plural}!\nUsage: {name} {usage}")
}

impl World {
    /// Config files are only written through YamlConfig's setters.
    fn edit_roles(
        &mut self,
        change: impl FnOnce(&mut sl_config::YamlConfig) -> std::io::Result<()>,
    ) -> Result<(), String> {
        let mut configs = self.permissions.configs.clone();
        change(&mut configs[0]).map_err(|e| e.to_string())?;
        self.permissions = permissions::Permissions::from_configs(configs);
        Ok(())
    }

    /// `name` is the text typed for the root command.
    pub(super) fn permissions_management(&mut self, n: Option<u32>, bits: u64, name: &str, args: &[&str]) -> Reply {
        let Some((sub, rest)) = args.split_first() else {
            return Ok(format!("Permissions manager help:\nSyntax: {name}{HELP}"));
        };
        let access = require(bits, &[MANAGEMENT]);
        match sub.to_ascii_lowercase().as_str() {
            "groups" => self.groups_text(n),
            "users" => access.map(|_| self.users_text()),
            "setgroup" => access.and_then(|_| self.set_member(name, rest)),
            "group" | "gr" => self.group_command(access, name, rest),
            _ => Ok("Unknown subcommand. Type \"pm\" for a list of valid subcommands.".into()),
        }
    }

    /// GroupsCommand.
    pub(super) fn groups_text(&self, n: Option<u32>) -> Reply {
        if let Some(sender) = n.map(|id| &self.sessions[&id]) {
            if !sender.bypass_bans && sender.permissions & (1 << MANAGEMENT) == 0 {
                return Err("You don't have permissions to execute this command.".into());
            }
        }
        let mut text = "Groups defined on this server:".to_string();
        for name in &self.permissions.order {
            let group = &self.permissions.groups[name];
            let hex = color_hex(&group.color).map_or("", |c| c.0);
            write!(text, "\n{name} ({}) - <color=#{hex}>{}</color> in color {}", group.bits, group.text, group.color).unwrap();
            for (i, code) in permissions::NAMES.iter().enumerate() {
                if group.bits & (1 << i) != 0 {
                    // PlayerPermissionsExtensions.GetPermissionTypeColor.
                    let color = match *code {
                        "AdminChat" | "ViewHiddenGlobalBadges" => "#BE83F2",
                        "Overwatch"
                        | "ViewHiddenBadges"
                        | "Noclip"
                        | "AFKImmunity"
                        | "FriendlyFireDetectorImmunity"
                        | "FriendlyFireDetectorTempDisable"
                        | "Vanish" => "#7FDB88",
                        _ => "#F54842",
                    };
                    write!(text, "<color={color}> {code}</color>").unwrap();
                }
            }
        }
        Ok(text)
    }

    /// UsersCommand.
    fn users_text(&self) -> String {
        let mut text = "Players with assigned groups:".to_string();
        let [roles, _, _, shared] = &self.permissions.configs;
        for item in roles.get_string_list("Members") {
            if let Some((user, group)) = item.split_once(": ") {
                write!(text, "\n{user} - {group}").unwrap();
            }
        }
        for item in shared.get_string_list("SharedMembers") {
            if let Some((user, group)) = item.split_once(": ") {
                write!(text, "\n{user} - {group} <color=#FFD700>[SHARED MEMBERSHIP]</color>").unwrap();
            }
        }
        text
    }

    /// SetGroupCommand of the permissions manager.
    fn set_member(&mut self, name: &str, args: &[&str]) -> Reply {
        let &[user, group, ..] = args else {
            return Err(at_least(name, 2, "UserId Group (-1 to remove)"));
        };
        let group = Some(group).filter(|&g| g != "-1");
        if group.is_some_and(|g| self.permissions.named(g).is_none()) {
            return Err(NO_GROUP.into());
        }
        self.edit_roles(|roles| roles.set_string_dictionary_item("Members", user, group))?;
        Ok("User permissions updated. If user is online, please use \"setgroup\" command to change it now (without this command, new role will be applied during next round).".into())
    }

    fn group_command(&mut self, access: Result<(), String>, name: &str, args: &[&str]) -> Reply {
        const INVALID: &str = "Invalid subcommand. Available commands: info, grant, setcolor, settag, enablecover.";
        let Some((sub, rest)) = args.split_first() else {
            return Ok(INVALID.into());
        };
        let sub = sub.to_ascii_lowercase();
        let (count, usage) = match sub.as_str() {
            "info" | "enablecover" | "disablecover" => (1, "Group Name"),
            "grant" | "revoke" => (2, "Group Name Permission Name"),
            "setcolor" => (2, "Group Name Color"),
            "settag" | "setag" => (2, "Group Name Tag"),
            _ => return Ok(INVALID.into()),
        };
        access?;
        if rest.len() < count {
            return Err(at_least(name, count, usage));
        }
        let id = rest[0];
        let value = rest.get(1).copied().unwrap_or_default();
        let group = self.permissions.named(id).ok_or(NO_GROUP)?;
        match sub.as_str() {
            "info" => {
                let flag = |value| if value { "True" } else { "False" };
                Ok(format!(
                    "Details of group {id}\nTag text: {}\nTag color: {}\nPermissions: {}\nCover: {}\nHidden by default: {}\nKick power: {}\nRequired kick power: {}",
                    group.text,
                    group.color,
                    group.bits,
                    flag(group.cover),
                    flag(group.hidden),
                    group.kick_power,
                    group.required_kick_power
                ))
            }
            "enablecover" | "disablecover" => {
                let enable = sub == "enablecover";
                self.edit_roles(|roles| roles.set_string(&format!("{id}_cover"), Some(if enable { "true" } else { "false" })))?;
                Ok(format!("{} cover for group {id}.", if enable { "Enabled" } else { "Disabled" }))
            }
            "setcolor" => {
                let (_, restricted) = color_hex(value)
                    .ok_or("The entered color was invalid! Type \"colors\" for a list of available colors.")?;
                if restricted {
                    return Err("The color you have chosen is restricted to global badges only.".into());
                }
                self.edit_roles(|roles| roles.set_string(&format!("{id}_color"), Some(value)))?;
                Ok(format!("Group color updated to: {value}"))
            }
            "settag" | "setag" => {
                self.edit_roles(|roles| roles.set_string(&format!("{id}_badge"), Some(value)))?;
                Ok("Group tag updated.".into())
            }
            _ => self.change_permission(value, sub == "grant"),
        }
    }

    /// GrantCommand and RevokeCommand: both look for the permission name, not
    /// the group, in the list of groups holding that permission.
    fn change_permission(&mut self, code: &str, grant: bool) -> Reply {
        if !permissions::NAMES.contains(&code) {
            return Err("Permission can't be found.".into());
        }
        let mut list = self.permissions.configs[0]
            .get_string_dictionary("Permissions")
            .get(code)
            .and_then(|groups| parse_comma_separated_string(groups))
            .ok_or("Permissions can't be found in the config.")?;
        match (list.iter().position(|g| g == code), grant) {
            (Some(_), true) => return Err("Group already has that permission.".into()),
            (None, false) => return Err("Group does not have that permission.".into()),
            (None, true) => list.push(code.into()),
            (Some(i), false) => {
                list.remove(i);
            }
        }
        list.sort();
        let list = format!("[{}]", list.join(", "));
        self.edit_roles(|roles| roles.set_string_dictionary_item("Permissions", code, Some(&list)))?;
        Ok("Permissions updated.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{round::CommandSender, test_support::Lobby};

    #[tokio::test]
    async fn groups_and_members_are_edited_in_the_configuration() {
        let path = std::env::temp_dir().join(format!("sl-groups-{}.txt", std::process::id()));
        std::fs::write(&path, "Roles:\n - owner\nowner_badge: Boss\nowner_color: red\nowner_cover: true\nMembers:\n - 1@steam: owner\nPermissions:\n - Noclip: [owner]\nend: 1\n").unwrap();
        let mut l = Lobby::new(1, Default::default()).await;
        let config = sl_config::YamlConfig::load(&path, true).unwrap();
        l.world.permissions = permissions::Permissions::load(&config);
        let mut run = |line: &str| {
            let tokens = crate::join::command_tokens(line);
            l.world.admin_command(&mut l.server, CommandSender::Console, tokens[0], &tokens[1..]).unwrap().1
        };
        assert!(run("pm").starts_with("Permissions manager help:\nSyntax: pm action\n"));
        assert_eq!(
            run("pm groups"),
            "Groups defined on this server:\nowner (2097152) - <color=#C50000>Boss</color> in color red<color=#7FDB88> Noclip</color>"
        );
        assert_eq!(run("pm group setcolor owner gold"), "The color you have chosen is restricted to global badges only.");
        assert_eq!(run("pm group setcolor owner mint"), "Group color updated to: mint");
        assert_eq!(run("pm gr disablecover owner"), "Disabled cover for group owner.");
        assert_eq!(run("pm group settag nobody x"), NO_GROUP);
        assert_eq!(run("pm group grant owner Noclip"), "Permissions updated.");
        assert_eq!(run("pm group grant owner Noclip"), "Group already has that permission.");
        assert!(run("pm setgroup 2@steam owner").starts_with("User permissions updated."));
        assert!(run("pm setgroup 1@steam -1").starts_with("User permissions updated."));
        assert_eq!(run("pm users"), "Players with assigned groups:\n2@steam - owner");
        assert!(run("pm group info owner").contains("Tag color: mint\nPermissions: 2097152\nCover: False"));
        assert!(l.world.permissions.group("2@steam").is_some() && l.world.permissions.group("1@steam").is_none());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(text.contains("owner_color: mint") && text.contains(" - Noclip: [Noclip, owner]"));
    }
}
