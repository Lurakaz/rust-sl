//! Commands for the Remote Admin panel, the server console and the console of players.
use crate::api::Player;
use serde::{Deserialize, Serialize};

/// Describes a command to [`Hooks::command`](crate::Hooks::command).
///
/// It works in the Remote Admin panel and in the server console unless told otherwise.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Command {
    pub(crate) name: String,
    pub(crate) aliases: Vec<String>,
    pub(crate) description: String,
    pub(crate) usage: String,
    pub(crate) permission: Option<String>,
    pub(crate) admin: bool,
    pub(crate) client: bool,
}
impl Command {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
            description: String::new(),
            usage: String::new(),
            permission: None,
            admin: true,
            client: false,
        }
    }
    /// Another name for the command.
    pub fn alias(mut self, name: impl Into<String>) -> Self {
        self.aliases.push(name.into());
        self
    }
    /// The text `help` shows.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
        self
    }
    /// The arguments, like `<player> [amount]`.
    pub fn usage(mut self, text: impl Into<String>) -> Self {
        self.usage = text.into();
        self
    }
    /// Only lets senders with this plugin permission use it. The server console always can.
    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }
    /// Also works in the console of players, as `.name`.
    pub fn client(mut self) -> Self {
        self.client = true;
        self
    }
    /// Works in the console of players and nowhere else.
    pub fn client_only(mut self) -> Self {
        self.client = true;
        self.admin = false;
        self
    }

    #[doc(hidden)]
    pub fn matches(&self, name: &str, client: bool) -> bool {
        (if client { self.client } else { self.admin })
            && std::iter::once(&self.name).chain(&self.aliases).any(|n| n.eq_ignore_ascii_case(name))
    }
    #[doc(hidden)]
    pub fn describe(&self) -> (&str, &[String], &str, &str) {
        (&self.name, &self.aliases, &self.description, &self.usage)
    }
    #[doc(hidden)]
    pub fn required_permission(&self) -> Option<&str> {
        self.permission.as_deref()
    }
    #[doc(hidden)]
    pub fn audiences(&self) -> (bool, bool) {
        (self.admin, self.client)
    }
}

/// Where a command was typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandOrigin {
    RemoteAdmin,
    /// The console of the server, or a query connection.
    #[default]
    ServerConsole,
    /// The console of a player, with a dot before the command.
    ClientConsole,
}

/// One use of a command.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CommandCall {
    /// The player who typed it, or `None` for the server console.
    pub player: Option<Player>,
    pub origin: CommandOrigin,
    /// The name or alias that was typed.
    pub name: String,
    pub args: Vec<String>,
}
impl CommandCall {
    pub fn arg(&self, index: usize) -> Option<&str> {
        self.args.get(index).map(String::as_str)
    }
    /// Reads an argument. The error says which one is missing or wrong.
    pub fn parse<T: std::str::FromStr>(&self, index: usize, name: &str) -> crate::Result<T> {
        let text = self.arg(index).ok_or_else(|| format!("Missing argument: {name}"))?;
        text.parse().map_err(|_| format!("Invalid {name}: {text}").into())
    }
    /// Every argument from `index` on, joined with spaces.
    pub fn rest(&self, index: usize) -> String {
        self.args.get(index..).unwrap_or_default().join(" ")
    }
    /// The players an argument selects, like the game's own commands do: ids (`2.5.7`), names,
    /// user ids or `*` for everyone. `me` is the sender.
    pub fn players(&self, index: usize) -> crate::Result<Vec<Player>> {
        let text = self.arg(index).ok_or("Missing argument: player")?;
        let found = match self.player {
            Some(player) if text.eq_ignore_ascii_case("me") => vec![player],
            _ => Player::select(text),
        };
        if found.is_empty() {
            return Err(format!("No player found: {text}").into());
        }
        Ok(found)
    }
    /// The name of the sender, or `SERVER CONSOLE`.
    pub fn sender_name(&self) -> String {
        self.player.map_or_else(|| "SERVER CONSOLE".into(), |p| p.nickname())
    }
    /// The server console has every permission.
    pub fn has_permission(&self, permission: &str) -> bool {
        self.player.is_none_or(|p| p.has_permission(permission))
    }
}
