//! `ServerConsole.NameFormatter`: the `{command,argument}` expressions of the server name and
//! the player list title, and the loop that refreshes the title.
use crate::{
    roles::{RoleTypeId as Role, Team},
    World,
};
use sl_core::Server;

const START: char = '{';
const END: char = '}';
const ESCAPE: char = '\\';
const SPLITTER: char = ',';

#[derive(Debug)]
enum Error {
    /// InvalidOperationException.
    Syntax(String),
    /// CommandInputException.
    Input { name: &'static str, value: String, message: String },
}
impl Error {
    /// Exception.Message.
    fn message(self) -> String {
        match self {
            Self::Syntax(message) | Self::Input { message, .. } => message,
        }
    }
    /// What TryProcessExpression returns.
    fn describe(self, source: &str) -> String {
        match self {
            Self::Syntax(text) => format!("Command interpolation ({source}) threw an error: {text}"),
            Self::Input { name, value, message } => format!(
                "A command errored in {source} command interpolation: {message}\nArgument name: {name}\nArgument value: {value}"
            ),
        }
    }
}
type Result<T> = std::result::Result<T, Error>;

fn syntax<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Syntax(text.into()))
}
fn quoted(args: &[String]) -> String {
    args.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(", ")
}
fn usage<T>(args: &[String], message: impl Into<String>) -> Result<T> {
    Err(Error::Input { name: "args", value: quoted(args), message: message.into() })
}
fn number(name: &'static str, text: &str) -> Result<f32> {
    let parsed = text.trim().replace(',', "").parse();
    parsed.map_err(|_| Error::Input { name, value: text.into(), message: "Could not parse.".into() })
}
fn boolean(name: &'static str, text: &str, message: &str) -> Result<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::Input { name, value: text.into(), message: message.into() }),
    }
}
/// Boolean.ToString.
fn flag(value: bool) -> String {
    if value { "True".into() } else { "False".into() }
}
use crate::settings::single_text as single;

/// Enum.TryParse: a member name or its number.
fn role(text: &str) -> Option<i32> {
    let text = text.trim();
    text.parse().ok().or_else(|| {
        let named = (-1..=31).filter_map(Role::from_i8).find(|r| format!("{r:?}") == text);
        named.map(|r| r as i32)
    })
}
fn team(text: &str) -> Option<i32> {
    const NAMES: [&str; 8] =
        ["SCPs", "FoundationForces", "ChaosInsurgency", "Scientists", "ClassD", "Dead", "OtherAlive", "Flamingos"];
    let text = text.trim();
    text.parse().ok().or_else(|| NAMES.iter().position(|n| *n == text).map(|i| i as i32))
}

/// ProcessArguments: the parts between top level commas.
fn split(raw: &[char]) -> Vec<String> {
    let (mut parts, mut start, mut depth, mut escaped) = (Vec::new(), 0, 0, false);
    for (i, &c) in raw.iter().enumerate() {
        match c {
            _ if escaped => escaped = false,
            ESCAPE => escaped = true,
            START => depth += 1,
            END => depth -= 1,
            SPLITTER if depth == 0 => {
                parts.push(raw[start..i].iter().collect());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(raw[start..].iter().collect());
    parts
}

struct Formatter<'a> {
    world: &'a World,
    srv: &'a Server,
}
impl Formatter<'_> {
    /// ProcessExpression.
    fn process(&self, raw: &str) -> Result<String> {
        let raw: Vec<char> = raw.chars().collect();
        let mut out = String::new();
        let (mut escaped, mut depth, mut start) = (false, 0, 0);
        for (i, &c) in raw.iter().enumerate() {
            match c {
                ESCAPE if !escaped => escaped = true,
                _ if escaped => {
                    escaped = false;
                    match c {
                        'n' => out.push('\n'),
                        ESCAPE => out.push(ESCAPE),
                        // The original drops these three.
                        START | END | SPLITTER => {}
                        _ => return syntax(format!("Unrecognized escape character at column {i}.")),
                    }
                }
                START => {
                    if depth == 0 {
                        start = i + 1;
                    }
                    depth += 1;
                }
                END => {
                    if depth == 0 {
                        return syntax(format!("Unmatched closing character at column {i}."));
                    }
                    depth -= 1;
                    if depth == 0 {
                        let args = split(&raw[start..i]);
                        match self.command(&args)? {
                            Some(text) => out.push_str(&text),
                            None => return syntax(format!("Invalid command at column {start}: {}", quoted(&args))),
                        }
                    }
                }
                _ if depth == 0 => out.push(c),
                _ => {}
            }
        }
        if escaped {
            return syntax("Unable to end string with an escape character.");
        }
        if depth > 0 {
            return syntax("Unmatched opening character(s).");
        }
        Ok(out)
    }

    /// GetRoundInfo of a number.
    fn round(&self, get: impl Fn(&crate::round::RoundSummary) -> String) -> String {
        self.world.round.summary.as_ref().map_or_else(|| "-1".into(), get)
    }
    /// GetRoundInfo of a text.
    fn round_text(&self, get: impl Fn(&crate::round::RoundSummary) -> String) -> String {
        self.world.round.summary.as_ref().map_or_else(|| "-".into(), get)
    }
    fn count(&self, test: impl Fn(Role) -> bool) -> i32 {
        let role = |id| self.world.current_role(id).map_or(Role::None, |r| r.role);
        self.world.hub_ids().into_iter().filter(|id| test(role(*id))).count() as i32
    }
    fn pair(&self, name: &str, args: &[String]) -> Result<[String; 2]> {
        let [_, a, b] = args else {
            return usage(args, format!("Invalid arguments. Use {name},[value A],[value B]"));
        };
        Ok([self.process(a)?, self.process(b)?])
    }
    /// StandardizedFloatComparison.
    fn floats(&self, name: &str, args: &[String]) -> Result<(f32, f32)> {
        let [a, b] = self.pair(name, args)?;
        Ok((number("value A", &a)?, number("value B", &b)?))
    }
    /// StandardizedBoolComparison.
    fn bools(&self, name: &str, args: &[String]) -> Result<(bool, bool)> {
        let [a, b] = self.pair(name, args)?;
        Ok((boolean("value A", &a, "Could not parse.")?, boolean("value B", &b, "Could not parse.")?))
    }
    /// StandardizedFloatRound. The original also reads the precision from the first argument.
    fn rounded(&self, name: &str, args: &[String], rounder: fn(f32) -> f32) -> Result<String> {
        let precision = match args.len() {
            2 => 0,
            3 => {
                let text = self.process(&args[1])?;
                number("value", &text)?;
                text.trim().parse::<i32>().map_err(|_| Error::Input {
                    name: "precision",
                    value: text,
                    message: "Could not parse.".into(),
                })?
            }
            _ => return usage(args, format!("Invalid arguments. Use {name},[value] OR {name},[value],[precision]")),
        };
        let scale = 10f64.powi(precision) as f32;
        Ok(single(rounder(number("value", &self.process(&args[1])?)? * scale) / scale))
    }

    /// The Commands table; `None` for an unknown name.
    fn command(&self, args: &[String]) -> Result<Option<String>> {
        let w = self.world;
        let name = args[0].as_str();
        let port = self.srv.cfg.bind_address.port();
        let slots = w.auth.config.max_players;
        Ok(Some(match name {
            "ip" => w.public_ip.clone(),
            "port" => port.to_string(),
            "number" => (i32::from(port) - 7776).to_string(),
            "version" => crate::VERSION.into(),
            "player_count" => w.ready_players().count().to_string(),
            "full_player_count" => {
                let count = w.ready_players().count() as i32;
                match args {
                    _ if count != slots => format!("{count}/{slots}"),
                    [_] => "FULL".into(),
                    [_, full] => self.process(full)?,
                    _ => return usage(args, "Invalid arguments. Use: full_player_count OR full_player_count,[full]"),
                }
            }
            "max_players" => slots.to_string(),
            "round_duration_minutes" => format!("{:02}", (w.round_length(self.srv) as i64 / 60) % 60),
            "round_duration_seconds" => format!("{:02}", w.round_length(self.srv) as i64 % 60),
            "kills" => self.round(|s| s.kills.to_string()),
            "alive_role" => {
                let [_, id] = args else {
                    return usage(args, "Invalid arguments. Use: alive_role,[role ID]");
                };
                let Some(id) = role(&self.process(id)?) else {
                    return Err(Error::Input { name: "role ID", value: args[1].clone(), message: "Could not parse.".into() });
                };
                self.round(|_| self.count(|r| r as i32 == id).to_string())
            }
            "alive_team" => {
                let [_, id] = args else {
                    return usage(args, "Invalid arguments. Use: alive_team,[team ID]");
                };
                let Some(id) = team(&self.process(id)?) else {
                    return Err(Error::Input { name: "team ID", value: args[1].clone(), message: "Could not parse.".into() });
                };
                self.round(|_| self.count(|r| r.team() as i32 == id).to_string())
            }
            "zombies_recalled" => self.round(|s| s.changed_into_zombies.to_string()),
            "scp_counter" => self.round_text(|s| {
                let alive = self.count(|r| r.team() == Team::Scps && r != Role::Scp0492);
                format!("{alive}/{}", s.class_list_start.scps_except_zombies)
            }),
            "scp_start" => self.round(|s| s.class_list_start.scps_except_zombies.to_string()),
            // Subtracts the zombies twice, like the original.
            "scp_killed" => self.round(|s| {
                let (scps, zombies) = (self.count(|r| r.team() == Team::Scps), self.count(|r| r == Role::Scp0492));
                (s.class_list_start.scps_except_zombies - scps - zombies).to_string()
            }),
            "scp_kills" => self.round(|s| s.killed_by_scps.to_string()),
            "classd_counter" => self.round(|s| format!("{}/{}", s.escaped_class_d, s.class_list_start.class_ds)),
            "classd_start" => self.round(|s| s.class_list_start.class_ds.to_string()),
            "classd_escaped" => self.round(|s| s.escaped_class_d.to_string()),
            "scientist_counter" => self.round_text(|s| format!("{}/{}", s.escaped_scientists, s.class_list_start.scientists)),
            "scientist_start" => self.round(|s| s.class_list_start.scientists.to_string()),
            "scientist_escaped" => self.round(|s| s.escaped_scientists.to_string()),
            "mtf_respawns" => self.round(|_| w.waves.units().len().saturating_sub(1).to_string()),
            "warhead_detonated" => {
                let detonated = w.warhead.detonated;
                match args {
                    [_] => self.round_text(|_| if detonated { "☢ WARHEAD DETONATED ☢".into() } else { String::new() }),
                    [_, yes, no] if w.round.summary.is_some() => self.process(if detonated { yes } else { no })?,
                    [_, _, _] => "-".into(),
                    _ => return usage(args, "Invalid arguments. Use: warhead_detonated OR warhead_detonated,[detonated],[undetonated]"),
                }
            }
            "random" => {
                let (min, max) = match args {
                    [_, max] => (0., number("max", &self.process(max)?)?),
                    [_, min, max] => (number("min", &self.process(min)?)?, number("max", &self.process(max)?)?),
                    _ => return usage(args, "Invalid arguments. Use: random,[max] OR random,[min],[max]"),
                };
                single(crate::unity_random::stream().float(min, max))
            }
            "random_list" => {
                if args.len() < 3 {
                    return usage(args, "Invalid arguments. Use: random_list,[entry 1],[entry 2]...");
                }
                let i = crate::unity_random::stream().int(1, args.len() as i32);
                self.process(&args[i as usize])?
            }
            "constant_e" => single(std::f32::consts::E),
            "constant_pi" => single(std::f32::consts::PI),
            "add" => self.floats(name, args).map(|(a, b)| single(a + b))?,
            "subtract" => self.floats(name, args).map(|(a, b)| single(a - b))?,
            "multiply" => self.floats(name, args).map(|(a, b)| single(a * b))?,
            "division" => self.floats(name, args).map(|(a, b)| single(a / b))?,
            "power" => self.floats(name, args).map(|(a, b)| single(f64::from(a).powf(b.into()) as f32))?,
            "log" => {
                let (value, base) = match args {
                    [_, value] => (number("value", &self.process(value)?)?, 10.),
                    [_, value, base] => (number("value", &self.process(value)?)?, number("base", &self.process(base)?)?),
                    _ => return usage(args, "Invalid arguments. Use log,[value] OR log,[value],[base]"),
                };
                single((f64::from(value).ln() / f64::from(base).ln()) as f32)
            }
            "ln" => {
                let Some(value) = args.get(1) else {
                    return usage(args, "Invalid arguments. Use ln,[value]");
                };
                single(f64::from(number("value", &self.process(value)?)?).ln() as f32)
            }
            "round" => self.rounded(name, args, f32::round_ties_even)?,
            "round_up" => self.rounded(name, args, f32::ceil)?,
            "round_down" => self.rounded(name, args, f32::floor)?,
            "equals" => match args {
                [_, a, b] => flag(a == b),
                _ => return usage(args, "Invalid arguments. Use equals,[object A],[object B]"),
            },
            "greater" => self.floats(name, args).map(|(a, b)| flag(a > b))?,
            "lesser" => self.floats(name, args).map(|(a, b)| flag(a < b))?,
            "greater_or_equal" => self.floats(name, args).map(|(a, b)| flag(a >= b))?,
            "lesser_or_equal" => self.floats(name, args).map(|(a, b)| flag(a <= b))?,
            "not" => match args {
                [_, value] => flag(!boolean("value", &self.process(value)?, "Error parsing value.")?),
                _ => return usage(args, "Invalid arguments. Use not,[value]"),
            },
            "or" => self.bools(name, args).map(|(a, b)| flag(a | b))?,
            "xor" => self.bools(name, args).map(|(a, b)| flag(a ^ b))?,
            "and" => self.bools(name, args).map(|(a, b)| flag(a & b))?,
            "if" => {
                let (yes, no) = match args {
                    [_, _, yes] => (yes.as_str(), ""),
                    [_, _, yes, no] => (yes.as_str(), no.as_str()),
                    _ => return usage(args, "Invalid arguments. Use if,[condition],[action] OR if,[condition],[action],[else action]"),
                };
                let condition = boolean("condition", &self.process(&args[1])?, "Could not parse.")?;
                self.process(if condition { yes } else { no })?
            }
            _ => return Ok(None),
        }))
    }
}

impl World {
    /// The hubs whose InstanceMode is ReadyClient.
    pub(crate) fn ready_players(&self) -> impl Iterator<Item = (u32, &crate::join::Session)> {
        self.sessions.iter().filter(|(_, s)| !s.dummy && s.user.is_some()).map(|(&id, s)| (id, s))
    }
    /// `RefreshOnlinePlayers`: the UserIDs the server list gets.
    pub fn online_users(&self) -> Vec<String> {
        self.ready_players().filter_map(|(_, s)| s.user.clone()).collect()
    }
    /// The players authenticated since the last call.
    pub fn take_new_players(&mut self) -> Vec<crate::NewPlayer> {
        std::mem::take(&mut self.new_players)
    }
    pub fn staff_access(&self) -> bool {
        self.permissions.staff_access()
    }
    /// The central server revoked the token of a player.
    pub fn reject_token(&mut self, srv: &mut Server, user: &str, reason: &str) {
        let found = self.sessions.iter().find(|(_, s)| s.user.as_deref() == Some(user)).map(|(&id, s)| (id, s.conn));
        if let Some((id, conn)) = found {
            tracing::info!("Authentication token of player {user} has been revoked by central server with reason: {reason}");
            self.game_console(srv, id, reason, "red");
            srv.kick(conn, reason);
        }
    }
    /// `RoundRestart.ServerRestartRound`, on the next update.
    pub fn request_round_restart(&mut self) {
        self.round.restart_pending = true;
    }
    /// `ServerConsole.Ip`.
    pub fn set_public_ip(&mut self, ip: String) {
        self.public_ip = ip;
    }

    /// TryProcessExpression; the error is what the console prints.
    fn format_name(&self, srv: &Server, raw: &str, source: &str) -> std::result::Result<String, String> {
        Formatter { world: self, srv }.process(raw).map_err(|e| e.describe(source))
    }
    /// RAConfigCommand's PLAYER_LIST_TITLE: `PlayerList.RefreshTitle` and the new title.
    pub(crate) fn set_title(&mut self, srv: &Server, title: &str) -> std::result::Result<String, String> {
        self.auth.config.player_list_title = title.into();
        let raw = if title.is_empty() { &self.auth.config.server_name } else { title };
        let name = Formatter { world: self, srv }.process(raw).map_err(Error::message)?;
        self.scene_config.name.clone_from(&name);
        Ok(name)
    }
    /// RefreshServerNameSafe; the title loop prints the errors.
    pub fn server_name(&self, srv: &Server) -> std::result::Result<String, String> {
        self.format_name(srv, &self.auth.config.server_name, "server name")
    }

    /// `PlayerList._RefreshTitleLoop`.
    pub(crate) fn update_title(&mut self, srv: &Server, dt: f32) {
        self.title_in -= dt;
        if self.title_in <= 0. {
            self.title_in = self.auth.config.player_list_title_rate;
            self.refresh_title(srv);
        }
    }
    /// `PlayerList.RefreshTitleSafe`.
    pub(crate) fn refresh_title(&mut self, srv: &Server) {
        let config = &self.auth.config;
        let title = &config.player_list_title;
        let raw = if title.is_empty() { &config.server_name } else { title };
        if *raw == self.scene_config.name && !raw.contains([START, END, ESCAPE]) {
            return;
        }
        let name = if title.is_empty() {
            self.server_name(srv).unwrap_or_else(|e| {
                tracing::info!("{e}");
                "Command errored".into()
            })
        } else {
            match self.format_name(srv, title, "player list title") {
                Ok(name) => name,
                Err(e) => return tracing::info!("{e}"),
            }
        };
        if name != self.scene_config.name {
            self.scene_config.name = name;
            self.refresh_scene_config();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::Lobby;

    #[tokio::test]
    async fn names_run_the_original_commands() {
        let mut l = Lobby::new(2, sl_config::GameConfig { max_players: 2, ..Default::default() }).await;
        l.world.set_public_ip("192.0.2.1".into());
        let run = |l: &Lobby, raw: &str| l.world.format_name(&l.server, raw, "server name");
        for (raw, expected) in [
            ("My <b>server</b> {ip}", "My <b>server</b> 192.0.2.1"),
            ("{player_count}/{max_players} {full_player_count}", "2/2 FULL"),
            ("{full_player_count,No room for {add,{player_count},1}}", "No room for 3"),
            ("{division,1,3} {multiply,2.5,4} {power,2,10}", "0.3333333 10 1024"),
            ("{if,{greater,{player_count},1},many,few}", "many"),
            ("{if,{not,true},x}|{xor,true,false}", "|True"),
            ("{round,2.5} {round_up,2.1} {log,1000}", "2 3 3"),
            ("{equals,a,a}{equals,a,b}", "TrueFalse"),
            ("a\\nb\\\\", "a\nb\\"),
        ] {
            assert_eq!(run(&l, raw).unwrap(), expected, "{raw}");
        }
        for (raw, error) in [
            ("{nope,1}", "Command interpolation (server name) threw an error: Invalid command at column 1: \"nope\", \"1\""),
            ("x}", "Command interpolation (server name) threw an error: Unmatched closing character at column 1."),
            ("{add,a,1}", "A command errored in server name command interpolation: Could not parse.\nArgument name: value A\nArgument value: a"),
        ] {
            assert_eq!(run(&l, raw).unwrap_err(), error);
        }
    }

    #[tokio::test]
    async fn the_title_follows_the_players() {
        let config = sl_config::GameConfig { server_name: "{player_count} online".into(), ..Default::default() };
        let mut l = Lobby::new(1, config).await;
        l.world.update_title(&l.server, 0.02);
        assert_eq!(l.world.scene_config.name, "1 online");
        assert_eq!(l.world.online_users().len(), 1);
        l.world.sessions.clear();
        l.world.update_title(&l.server, 1.);
        assert_eq!(l.world.scene_config.name, "1 online");
        l.world.update_title(&l.server, 5.);
        assert_eq!(l.world.scene_config.name, "0 online");
        l.world.auth.config.player_list_title = "Title".into();
        l.world.refresh_title(&l.server);
        assert_eq!(l.world.scene_config.name, "Title");
    }
}
