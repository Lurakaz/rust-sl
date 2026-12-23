//! CommandSystem.Commands.RemoteAdmin.WaveCommand.
use super::*;

const NAMES: [&str; 4] = [
    "NtfSpawnWave",
    "ChaosSpawnWave",
    "NtfMiniWave",
    "ChaosMiniWave",
];
const ALIASES: [&[&str]; 4] = [
    &["NTF", "MTF", "MobileTaskForces", "NineTailedFox"],
    &["CI", "Chaos", "ChaosInsurgency"],
    &["NTFMini", "MTFMini", "MiniMTF", "MiniNTF"],
    &["ChaosMini", "CIMini", "MiniCI", "MiniChaos"],
];
fn lookup(name: &str) -> Option<usize> {
    NAMES.iter().enumerate().position(|(i, s)| {
        s.eq_ignore_ascii_case(name) || ALIASES[i].iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}
fn syntax(msg: &str) -> String {
    format!("{msg}. The correct syntax is \"wave set <wave> <flag> <value>\". Available flags:\n- Pause\n- Timer\n- Tokens\n- Trigger\n- None")
}

impl World {
    pub(crate) fn wave_command(
        &mut self,
        srv: &mut Server,
        args: &[&str],
    ) -> Result<String, String> {
        let sub = args.first().copied().unwrap_or("").to_ascii_lowercase();
        let key = args.get(1).copied();
        match sub.as_str() {
            "list" | "lst" | "ls" | "l" => Ok(format!(
                "These are all the existing waves:\n- {}",
                NAMES.join("\n- ")
            )),
            "debug" | "get" | "gt" | "g" => {
                let search = key
                    .ok_or("You must specify a wave to get the information from.")?
                    .to_ascii_lowercase();
                Ok(NAMES
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.to_ascii_lowercase().contains(&search))
                    .map(|(i, _)| self.wave_debug(i))
                    .collect::<Vec<_>>()
                    .join("\n\n"))
            }
            "spawn" | "sp" | "fs" | "force" => {
                let syntax = |msg: &str| {
                    format!("{msg}. The correct syntax is \"wave spawn <wave> [forceSpawn? (true/false)]")
                };
                let i = lookup(key.ok_or_else(|| syntax("Not enough arguments"))?)
                    .ok_or_else(|| syntax("No wave was found"))?;
                let forced = args.get(2).is_some_and(|s| s.eq_ignore_ascii_case("true"));
                if forced {
                    self.spawn_wave(srv, i);
                } else {
                    self.waves.queue = Queue::Selected(i);
                }
                Ok(format!(
                    "Action completed, {} was {}spawned.",
                    NAMES[i],
                    if forced { "force " } else { "" }
                ))
            }
            "forcepause" | "pauseforce" => {
                let i = key.and_then(lookup).ok_or("Specified wave not found")?;
                let paused = match args.get(2) {
                    None => !self.waves.waves[i].forced,
                    Some(s) if s.eq_ignore_ascii_case("true") => true,
                    Some(s) if s.eq_ignore_ascii_case("false") => false,
                    Some(_) => {
                        return Err("Unable to parse boolean value of the pause status".into())
                    }
                };
                self.waves.waves[i].forced = paused;
                self.wave_update(srv, i, 0);
                Ok(format!(
                    "Wave {} timer is {} paused.",
                    NAMES[i],
                    if paused { "now" } else { "no longer" }
                ))
            }
            "set" | "st" | "s" => {
                let [_, name, flag, value, ..] = args else {
                    return Err(syntax("Not enough arguments"));
                };
                let flag = match flag.to_ascii_lowercase().as_str() {
                    "pause" | "2" => "Pause",
                    "timer" | "1" => "Timer",
                    "tokens" | "8" => "Tokens",
                    "trigger" | "4" => "Trigger",
                    "influence" | "none" | "0" => "None",
                    other
                        if matches!(other, "spawn" | "all" | "max")
                            || other.parse::<u8>().is_ok() =>
                    {
                        return Err(syntax("Specified flag has no specified action"))
                    }
                    _ => return Err(syntax("Specified flag does not exist")),
                };
                let invalid = || syntax("No wave was found");
                let i = lookup(name).ok_or_else(invalid)?;
                let relative = value.starts_with(['+', '-']);
                let number = || {
                    value
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(invalid)
                };
                match flag {
                    "Tokens" => {
                        let n = value.parse::<i32>().map_err(|_| invalid())?;
                        let old = if relative {
                            self.waves.waves[i].tokens
                        } else {
                            0
                        };
                        self.waves.waves[i].tokens = old.saturating_add(n).max(0);
                        self.wave_update(srv, i, TOKENS);
                    }
                    "Timer" => {
                        let old = if relative {
                            self.waves.waves[i].elapsed
                        } else {
                            0.
                        };
                        self.waves.waves[i].elapsed = old + number()?;
                        self.wave_update(srv, i, TIMER);
                    }
                    "Pause" => {
                        self.waves.waves[i].pause_until = self.uptime + number()?;
                        self.wave_update(srv, i, PAUSE);
                    }
                    "Trigger" => {
                        self.wave_update(srv, i, TRIGGER);
                        if i == 0 {
                            self.start_ntf_arrival(srv);
                        }
                    }
                    _ => {
                        let old = self.waves.influence[i % 2 + 1];
                        let delta = if relative { number()? } else { number()? - old };
                        let faction = if i % 2 == 0 {
                            Faction::FoundationStaff
                        } else {
                            Faction::FoundationEnemy
                        };
                        self.wave_reward(srv, faction, delta.max(-old), 0.);
                    }
                }
                Ok(format!("Set {}'s {flag} to {value}.", NAMES[i]))
            }
            _ => Err(
                "Unknown subcommand.\nUsage: wave set/get/list/spawn <wave> [type] [value].".into(),
            ),
        }
    }

    fn wave_debug(&self, i: usize) -> String {
        let w = &self.waves.waves[i];
        let interfaces = if i >= 2 {
            "IMiniWave, ILimitedWave, IAnimatedWave, IAnnouncedWave"
        } else {
            "IAnimatedWave, ILimitedWave, IAnnouncedWave"
        };
        let mut s=format!("<b>Instance:</b> {} ({interfaces})\n<b>Time Passed:</b> {}\n<b>Time Left:</b> {}\n<b>Spawns after</b> {} <b>seconds.</b>\n<b>Timer ",NAMES[i],w.elapsed,w.remaining(),w.interval);
        if w.paused(
            self.uptime,
            self.warhead.deadman_active && !self.warhead.detonated,
        ) {
            write!(
                s,
                "<u>IS</u> paused for</b> {}<b>.</b>",
                (w.pause_until - self.uptime).max(0.).round_ties_even()
            )
            .unwrap();
        } else {
            s.push_str("is <u>NOT</u> paused.</b>");
        }
        let state = if !self.auth.config.wave_enabled[i] {
            "is <color=red>disabled</color>."
        } else if w.remaining() <= 0. {
            "<u>IS</u> ready to spawn."
        } else {
            "is <u>NOT</u> ready to spawn.</b>"
        };
        write!(s,"\n<b>Wave {state}\n<b>Wave Size:</b> {}\n<b>Wave has</b> {} <b>tokens.</b>\n<b>Wave starts with</b> {} <b>tokens.</b>",self.wave_cap(i),w.tokens,usize::from(i<2)).unwrap();
        if i < 2 {
            write!(
                s,
                "\n{} <b>has</b> {} <b>points.</b>",
                if i == 0 {
                    "FoundationStaff"
                } else {
                    "FoundationEnemy"
                },
                self.waves.influence[i + 1]
            )
            .unwrap();
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use crate::{round::CommandSender, test_support::Lobby};
    #[tokio::test]
    async fn wave_aliases_access_relative_updates_and_pause() {
        let mut l = Lobby::new(1, Default::default()).await;
        let id = l.players[0];
        let w = &mut l.world;
        let srv = &mut l.server;
        assert!(
            !w.player_command(srv, CommandSender::Player(id), "wv", &["list"])
                .unwrap()
                .0
        );
        w.sessions.get_mut(&id).unwrap().permissions = 1 << 8;
        assert!(
            w.player_command(srv, CommandSender::Player(id), "wv", &["l"])
                .unwrap()
                .0
        );
        assert_eq!(
            w.wave_command(srv, &["s", "ci", "tokens", "+3"]).unwrap(),
            "Set ChaosSpawnWave's Tokens to +3."
        );
        assert_eq!(w.waves.waves[1].tokens, 4);
        w.wave_command(srv, &["st", "miniNTF", "timer", "80"])
            .unwrap();
        w.wave_command(srv, &["set", "NTFMini", "timer", "-10"])
            .unwrap();
        assert_eq!(w.waves.waves[2].elapsed, 70.);
        w.wave_command(srv, &["pauseforce", "mtf"]).unwrap();
        assert!(w.waves.waves[0].forced);
        assert!(w
            .wave_command(srv, &["get", "Ntf"])
            .unwrap()
            .contains("NtfMiniWave"));
        assert!(w.wave_command(srv, &["set", "xxx", "tokens", "1"]).is_err());
    }
}
