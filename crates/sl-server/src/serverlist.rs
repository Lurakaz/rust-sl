//! The public server list (`ServerConsole.RefreshServerData`, its verification token, the
//! `!` central commands and `AuthenticatorQuery`) is not part of the public source.
//!
//! The server is never registered on the list and can't be verified until Northwood
//! approves it. This stub keeps the interface the rest of the server uses, so the full
//! implementation can be restored by replacing this file.
use crate::{central::{self, Central}, shared::Shared};
use parking_lot::Mutex;
use sl_config::GameConfig;
use sl_game::NewPlayer;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use tracing::{error, info};

/// `ServerInitializer.IpRetryDelay`.
const IP_RETRY: Duration = Duration::from_secs(180);

/// Why the server is never listed or verified.
pub const DISABLED: &str = "Public server list support is not included in this build: the server will not be listed or verified.";

/// What an answer of the central server asks the game to do. Without the list there are
/// no answers, so nothing sends these.
#[allow(dead_code)]
#[derive(Debug, PartialEq)]
pub enum Action {
    Restart,
    RoundRestart,
    RefreshKey,
    Reject { user: String, reason: String },
    Challenge { challenge: String, response: String },
}

/// The game state the list would report. Nothing reads it in this build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot;
impl Snapshot {
    pub fn new(_cfg: &GameConfig, _staff_ra: bool, _players: Vec<String>, _name: String) -> Self {
        Self
    }
}

/// Why the server isn't sent to the list: always [`DISABLED`].
pub fn refusal(_cfg: &GameConfig) -> Option<String> {
    Some(DISABLED.to_owned())
}

pub struct ServerList {
    central: Central,
    shared: Arc<Shared>,
    pub snapshot: Mutex<Snapshot>,
    /// `NewPlayers`.
    pub new_players: Mutex<Vec<NewPlayer>>,
}

impl ServerList {
    pub fn new(central: Central, _token_path: PathBuf, shared: Arc<Shared>, _port: u16, _actions: UnboundedSender<Action>) -> Arc<Self> {
        Arc::new(Self { central, shared, snapshot: Default::default(), new_players: Default::default() })
    }

    /// CreateLobby's external address, which the original waits for before it starts.
    /// This only asks for the address and registers nothing.
    pub async fn find_ip(&self, configured: &str) {
        if configured == "127.0.0.1" {
            *self.shared.ip.write() = configured.into();
            return;
        }
        if configured != "auto" {
            info!("Custom config detected. Your server IP address is {configured}");
            *self.shared.ip.write() = configured.into();
            return;
        }
        info!("Obtaining your external IP address...");
        let site = self.central.standard_url();
        loop {
            match central::get_text(&format!("{site}ip.php")).await {
                Ok(ip) => {
                    info!("Done, your server IP address is {ip}");
                    *self.shared.ip.write() = ip;
                    return;
                }
                Err(e) => error!("Error: connection to {site} failed. Website returned: {e} | Retrying in {} seconds...", IP_RETRY.as_secs()),
            }
            tokio::time::sleep(IP_RETRY).await;
        }
    }

    /// The list thread: does nothing in this build.
    pub async fn run(self: Arc<Self>) {
        self.new_players.lock().clear();
    }

    /// `EnterCommand` for a line that starts with `!`: refused without contacting anything.
    pub fn command(self: &Arc<Self>, _line: &str) -> &'static str {
        DISABLED
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    #[test]
    fn the_server_is_never_listed_or_verified() {
        let shared = Shared::new(crate::idle::IdleMode::new(false, 0, 0, 1));
        let (tx, _rx) = unbounded_channel();
        let list = ServerList::new(Central::default(), PathBuf::new(), shared, 7777, tx);
        let cfg = GameConfig { online_mode: true, ..Default::default() };
        assert_eq!(refusal(&cfg).as_deref(), Some(DISABLED));
        assert_eq!(list.command("!verify static"), DISABLED);
        assert_eq!(list.command("!verify dynamic"), DISABLED);
    }
}
