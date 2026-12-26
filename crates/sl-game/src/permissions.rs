//! PermissionsHandler and the signed BadgeToken access policy.
use crate::HashMap;
use sl_config::{yaml::parse_comma_separated_string, YamlConfig};

// PlayerPermissions, in bit order.
pub(crate) const NAMES: [&str; 32] = [
    "KickingAndShortTermBanning",
    "BanningUpToDay",
    "LongTermBanning",
    "ForceclassSelf",
    "ForceclassToSpectator",
    "ForceclassWithoutRestrictions",
    "GivingItems",
    "WarheadEvents",
    "RespawnEvents",
    "RoundEvents",
    "SetGroup",
    "GameplayData",
    "Overwatch",
    "FacilityManagement",
    "PlayersManagement",
    "PermissionsManagement",
    "ServerConsoleCommands",
    "ViewHiddenBadges",
    "ServerConfigs",
    "Broadcasting",
    "PlayerSensitiveDataAccess",
    "Noclip",
    "AFKImmunity",
    "AdminChat",
    "ViewHiddenGlobalBadges",
    "Announcer",
    "Effects",
    "FriendlyFireDetectorImmunity",
    "FriendlyFireDetectorTempDisable",
    "ServerLogLiveFeed",
    "ExecuteAs",
    "Vanish",
];
const FULL: u64 = u32::MAX as u64;
// PlayerPermissionsExtensions.GetPermissionType excludes view-only and misc flags.
const RA: u64 = FULL
    & !(0x1000
        | 0x20000
        | 0x200000
        | 0x400000
        | 0x800000
        | 0x1000000
        | 0x8000000
        | 0x10000000
        | 0x80000000);
pub fn access(bits: u64) -> (bool, bool) {
    (bits & RA != 0, bits & 0x800 != 0)
}

#[derive(Default, serde::Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Claims {
    pub staff: bool,
    management: bool,
    global_banning: bool,
    remote_admin: bool,
    overwatch_mode: bool,
    ra_permissions: u64,
}
impl Claims {
    pub fn global_kick(&self) -> bool {
        self.management || self.global_banning
    }
}

#[derive(Clone)]
pub struct Group {
    pub text: String,
    pub color: String,
    pub cover: bool,
    pub hidden: bool,
    pub bits: u64,
    pub kick_power: u8,
    pub required_kick_power: u8,
}
pub struct Permissions {
    /// RolesConfig, the sharing settings, SharedGroupsConfig and SharedGroupsMembersConfig.
    pub(crate) configs: [YamlConfig; 4],
    pub(crate) groups: HashMap<String, Group>,
    /// The keys of `groups` in configuration order.
    pub(crate) order: Vec<String>,
    members: HashMap<String, String>,
    northwood: bool,
    staff: bool,
    manager: bool,
    ban_team: bool,
    /// PersistentOverwatchTracker's "persistent_overwatch" from RolesConfig.
    pub persistent_overwatch: bool,
    /// "allow_central_server_commands_as_ServerConsoleCommands" from RolesConfig.
    pub central_commands: bool,
    /// "override_password" and "override_password_role" from RolesConfig.
    pub(crate) override_password: String,
    pub(crate) override_role: String,
}
impl Permissions {
    pub fn load(cfg: &YamlConfig) -> Self {
        let empty = YamlConfig::default();
        Self::shared(cfg, &empty, &empty, &empty)
    }
    pub fn shared(
        cfg: &YamlConfig,
        sharing: &YamlConfig,
        shared: &YamlConfig,
        shared_members: &YamlConfig,
    ) -> Self {
        Self::from_configs([cfg, sharing, shared, shared_members].map(Clone::clone))
    }
    pub(crate) fn from_configs(configs: [YamlConfig; 4]) -> Self {
        let [cfg, sharing, shared, shared_members] = &configs;
        let mut groups = HashMap::default();
        let mut order = Vec::new();
        let mode = sharing
            .get_string("groups_sharing_mode", "")
            .to_ascii_lowercase();
        let include = sharing.get_string_list("groups_opt_in_list");
        let exclude = sharing.get_string_list("groups_opt_out_list");
        let mut names = cfg.get_string_list("Roles");
        names.extend(
            shared
                .get_string_list("SharedRoles")
                .into_iter()
                .filter(|g| match mode.as_str() {
                    "all" => true,
                    "opt-in" => include.contains(g),
                    "opt-out" => !exclude.contains(g),
                    _ => false,
                }),
        );
        let source = |key: &str| {
            if cfg.get_keys().any(|k| k == key) {
                cfg
            } else {
                shared
            }
        };
        for name in names {
            let badge = format!("{name}_badge");
            let color = format!("{name}_color");
            let text = source(&badge).get_string(&badge, "");
            let color = source(&color).get_string(&color, "");
            if text.is_empty() || color.is_empty() {
                continue;
            }
            let cover = format!("{name}_cover");
            let hidden = format!("{name}_hidden");
            let cover = source(&cover).get_bool(&cover, true);
            let hidden = source(&hidden).get_bool(&hidden, false);
            let kick = format!("{name}_kick_power");
            let required = format!("{name}_required_kick_power");
            if !groups.contains_key(&name) {
                order.push(name.clone());
            }
            groups.entry(name).or_insert(Group {
                text,
                color,
                cover,
                hidden,
                bits: 0,
                kick_power: source(&kick).get_byte(&kick, 0),
                required_kick_power: source(&required).get_byte(&required, 0),
            });
        }
        for (permission, roles) in cfg
            .get_string_dictionary("Permissions")
            .into_iter()
            .chain(shared.get_string_dictionary("SharedPermissions"))
        {
            let Some(bit) = NAMES.iter().position(|&s| s == permission) else {
                continue;
            };
            for name in parse_comma_separated_string(&roles).unwrap_or_default() {
                if let Some(group) = groups.get_mut(&name) {
                    group.bits |= 1 << bit;
                }
            }
        }
        let mut members: HashMap<_, _> = shared_members.get_string_dictionary("SharedMembers").into_iter().collect();
        members.extend(cfg.get_string_dictionary("Members"));
        members.retain(|_, g| groups.contains_key(g));
        let flag = |key: &str, default| cfg.get_bool(key, default);
        Self {
            groups,
            order,
            members,
            northwood: flag("enable_northwood_access", false),
            staff: flag("enable_staff_access", false),
            manager: flag("enable_manager_access", true),
            ban_team: flag("enable_banteam_access", true),
            persistent_overwatch: flag("persistent_overwatch", true),
            central_commands: flag("allow_central_server_commands_as_ServerConsoleCommands", false),
            override_password: cfg.get_string("override_password", "none"),
            override_role: cfg.get_string("override_password_role", "owner"),
            configs,
        }
    }
    /// `PermissionsHandler.StaffAccess`.
    pub fn staff_access(&self) -> bool {
        self.staff
    }
    pub fn named(&self, name: &str) -> Option<&Group> {
        self.groups.get(name)
    }
    pub fn effective_group(&self, user: &str, assignment: Option<&str>) -> Option<&Group> {
        match assignment {
            Some("-1") => None,
            Some(name) => self.named(name),
            None => self.group(user),
        }
    }
    /// The name of [`Self::effective_group`].
    pub fn group_name<'a>(&'a self, user: &str, assignment: Option<&'a str>) -> Option<&'a str> {
        let name = assignment.or_else(|| self.members.get(user).map(String::as_str))?;
        self.named(name).map(|_| name)
    }
    pub fn group(&self, user: &str) -> Option<&Group> {
        self.groups.get(self.members.get(user)?)
    }
    pub fn global(&self, c: &Claims, verified: bool) -> u64 {
        let mut bits = 0;
        if (c.management || c.global_banning) && verified {
            bits |= 0x900000;
        }
        if c.overwatch_mode {
            bits |= 0x1000;
        }
        if c.staff || c.management || c.global_banning {
            bits |= 0x1020000;
        }
        if (c.staff && self.northwood)
            || (c.remote_admin && self.staff)
            || (c.management && (self.manager || self.staff || verified))
            || (c.global_banning && (self.ban_team || self.staff || verified))
        {
            bits |= if c.ra_permissions == 0 || self.northwood {
                FULL
            } else {
                c.ra_permissions
            };
        }
        bits
    }
}
#[test]
fn group_and_signed_rights_are_independent_of_badge_visibility() {
    let p=Permissions::load(&YamlConfig::from_text("Roles: [mod]\nmod_badge: Mod\nmod_color: red\nmod_hidden: true\nMembers:\n - jo@steam: mod\nPermissions:\n - GameplayData: [mod]\n - Noclip: [mod]"));
    assert!(p.group("other").is_none());
    let g = p.group("jo@steam").unwrap();
    assert!(g.cover && g.hidden);
    assert_eq!(g.bits, 0x200800);
    assert_eq!(access(g.bits), (true, true));
    let mut c = Claims {
        staff: true,
        overwatch_mode: true,
        remote_admin: true,
        ra_permissions: 1,
        ..Default::default()
    };
    assert_eq!(access(p.global(&c, true)), (false, false));
    c.management = true;
    assert_eq!(access(p.global(&c, false)), (true, false));
    let limited = Permissions::load(&YamlConfig::from_text("enable_manager_access: false"));
    assert_eq!(access(limited.global(&c, false)), (false, false));
    assert_eq!(limited.global(&c, true), 0x1921001);
    c.ra_permissions = 0;
    assert_eq!(p.global(&c, false), FULL);
}

pub fn view_hidden(bits: u64, global: bool) -> bool {
    bits & if global { 1 << 24 } else { 1 << 17 } != 0
}
pub fn real_ids(bits: u64, staff: bool) -> bool {
    staff || bits & 18_007_046 != 0
}

#[derive(serde::Deserialize)]
pub(crate) struct Command {
    pub command: String,
    pub aliases: Vec<String>,
    pub usage: Option<Vec<String>>,
    pub description: Option<String>,
    pub hidden: bool,
}
pub(crate) fn catalog() -> &'static [Command] {
    static COMMANDS: std::sync::OnceLock<Vec<Command>> = std::sync::OnceLock::new();
    COMMANDS.get_or_init(|| serde_json::from_str(include_str!("../../../data/ra_commands.json")).unwrap())
}

/// CommandHandler.TryGetCommand by name or alias.
pub(crate) fn command(name: &str) -> Option<&'static Command> {
    let alias = |c: &&Command| c.aliases.iter().any(|a| a.eq_ignore_ascii_case(name));
    let commands = catalog();
    commands.iter().find(alias).or_else(|| commands.iter().find(|c| c.command.eq_ignore_ascii_case(name)))
}

/// One ICommand of a built-in handler, with its subcommands (data/commands.json).
#[derive(serde::Deserialize)]
pub(crate) struct Node {
    pub command: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub hidden: bool,
    /// Type.FullName.
    #[serde(rename = "type")]
    pub class: String,
    pub commands: Option<Vec<Node>>,
}
/// RemoteAdminCommandHandler, ClientCommandHandler and GameConsoleCommandHandler.
#[derive(serde::Deserialize)]
pub(crate) struct Handlers {
    pub ra: Vec<Node>,
    pub client: Vec<Node>,
    pub console: Vec<Node>,
}
pub(crate) fn handlers() -> &'static Handlers {
    static HANDLERS: std::sync::OnceLock<Handlers> = std::sync::OnceLock::new();
    HANDLERS.get_or_init(|| serde_json::from_str(include_str!("../../../data/commands.json")).unwrap())
}
/// CommandHandler.TryGetCommand.
pub(crate) fn node<'a>(commands: &'a [Node], name: &str) -> Option<&'a Node> {
    let alias = |c: &&Node| c.aliases.iter().any(|a| a.eq_ignore_ascii_case(name));
    commands.iter().find(alias).or_else(|| commands.iter().find(|c| c.command.eq_ignore_ascii_case(name)))
}

/// The CommandData the panel completes commands with: the game's and then those of plugins.
pub(crate) fn commands(plugins: &[sl_plugin::command::Command]) -> Vec<u8> {
    let mut w = sl_mirror::NetworkWriter::new();
    let mut count = 0;
    let mut add = |name: &str, usage: Option<&[&str]>, description: Option<&str>, aliases: &[String], hidden| {
        // Strings over the limit of Mirror only come from plugins, which lose the command here.
        let fits = |text: &str| text.len() < 32_000;
        if !std::iter::once(name).chain(description).chain(usage.iter().copied().flatten().copied()).all(fits) {
            return;
        }
        w.write_string(Some(name)).unwrap();
        w.write_i32(usage.map_or(-1, |u| u.len() as i32));
        for arg in usage.into_iter().flatten() {
            w.write_string(Some(arg)).unwrap();
        }
        w.write_string(description).unwrap();
        w.write_string(None).unwrap();
        w.write_bool(hidden);
        for alias in aliases.iter().filter(|a| fits(a)) {
            w.write_string(Some(alias)).unwrap();
            w.write_i32(-1);
            w.write_string(None).unwrap();
            w.write_string(Some(name)).unwrap();
            w.write_bool(hidden);
            count += 1;
        }
        count += 1;
    };
    for c in catalog() {
        let usage: Option<Vec<&str>> = c.usage.as_ref().map(|u| u.iter().map(String::as_str).collect());
        add(&c.command, usage.as_deref(), c.description.as_deref(), &c.aliases, c.hidden);
    }
    for c in plugins.iter().filter(|c| c.audiences().0) {
        let (name, aliases, description, usage) = c.describe();
        let usage: Vec<&str> = usage.split_whitespace().collect();
        add(name, Some(&usage), Some(description), aliases, false);
    }
    let mut data = i32::to_le_bytes(count).to_vec();
    data.extend(w.as_slice());
    data
}

#[test]
fn shared_roles_merge_fields_and_rights_but_local_members_win() {
    let p=Permissions::shared(
        &YamlConfig::from_text("mod_color: red\nmod_kick_power: 13\nMembers:\n - a: excluded\nPermissions:\n - GameplayData: [mod]"),
        &YamlConfig::from_text("groups_sharing_mode: opt-in\ngroups_opt_in_list: [mod]"),
        &YamlConfig::from_text("SharedRoles: [mod, excluded]\nmod_color: green\nmod_kick_power: 2\nmod_required_kick_power: 14\nmod_badge: Mod\nexcluded_badge: X\nexcluded_color: blue\nSharedPermissions:\n - AdminChat: [mod]"),
        &YamlConfig::from_text("SharedMembers:\n - a: mod\n - b: mod"));
    assert!(p.group("a").is_none());
    let g = p.group("b").unwrap();
    assert_eq!(g.color, "red");
    assert_eq!((g.kick_power, g.required_kick_power), (13, 14));
    assert_eq!(g.bits, 0x800800);
    assert!(!real_ids(g.bits, false));
    assert!(real_ids(2, false) && real_ids(0, true));
    assert!(view_hidden(1 << 17, false) && !view_hidden(1 << 17, true));
    assert!(view_hidden(1 << 24, true) && !view_hidden(1 << 24, false));
}

#[test]
fn command_catalog_includes_aliases() {
    let data = commands(&[]);
    let mut r = sl_mirror::NetworkReader::new(&data);
    let mut alias = false;
    for _ in 0..r.read_i32().unwrap() {
        let name = r.read_string().unwrap().unwrap();
        for _ in 0..r.read_i32().unwrap() {
            r.read_string().unwrap();
        }
        r.read_string().unwrap();
        let parent = r.read_string().unwrap();
        r.read_bool().unwrap();
        if name == "opendoor" {
            alias = parent == Some("open");
        }
    }
    assert!(alias);
    assert_eq!(r.remaining(), 0);
}
