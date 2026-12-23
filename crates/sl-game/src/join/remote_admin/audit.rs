//! The ServerLogs entry of every Remote Admin command that writes one.
use super::*;
use crate::server_logs::{Module, Type};

/// A command and its targets as they were before it ran.
pub(super) struct Audit {
    /// Canonical path, e.g. `warhead cancel`.
    path: String,
    sender: String,
    targets: Vec<(u32, String)>,
    /// Arguments after the subcommands, and after the player list.
    args: Vec<String>,
    rest: Vec<String>,
}

impl World {
    pub(super) fn begin_audit(&self, n: Option<u32>, name: &str, args: &[&str]) -> Audit {
        let mut path = String::new();
        let mut used = 0usize;
        let mut commands = &permissions::handlers().ra[..];
        for word in std::iter::once(&name).chain(args) {
            let Some(node) = permissions::node(commands, word) else {
                break;
            };
            if used > 0 {
                path.push(' ');
            }
            path += &node.command;
            used += 1;
            match &node.commands {
                Some(next) => commands = next,
                None => break,
            }
        }
        let args = args.get(used.saturating_sub(1)..).unwrap_or_default();
        let (ids, rest) = self.ra_targets(args);
        Audit {
            path,
            sender: self.sender_name(n),
            targets: ids.into_iter().map(|id| (id, self.logged_name(id))).collect(),
            args: args.iter().map(ToString::to_string).collect(),
            rest,
        }
    }

    /// `response` of a command that succeeded.
    pub(super) fn finish_audit(&mut self, audit: Audit, response: &str) {
        let Audit { path, sender: s, targets, args, rest } = audit;
        let mut kind = Type::GameChanging;
        let mut module = Module::Administrative;
        let arg = |i: usize| args.get(i).map_or("", String::as_str);
        let param = |i: usize| rest.get(i).map_or("", String::as_str);
        let names = targets.iter().map(|t| t.1.as_str()).collect::<Vec<_>>().join(", ");
        // `player{1}{2}` of the list commands.
        let players = format!("player{}{names}", if targets.len() == 1 { " " } else { "s " });
        let reason = |from: usize| match rest.get(from..).unwrap_or_default().join(" ") {
            text if text.is_empty() => "(none)".to_string(),
            text => text,
        };
        let on = response.contains("enabled") || response.contains("WILL");
        let mut out = Vec::new();
        let mut each = |text: &dyn Fn(&str) -> String| out.extend(targets.iter().map(|t| text(&t.1)));
        match path.as_str() {
            "ban" => each(&|t| format!("{s} banned player {t}. Ban duration: {}. Reason: {}.", param(0), reason(1))),
            "offlineban" => {
                let id = if arg(0).contains('@') { "UserID" } else { "IP address" };
                let text = match args.get(2..).unwrap_or_default().join(" ") {
                    text if text.is_empty() => "(none)".into(),
                    text => text,
                };
                out.push(format!("{s} banned an offline player with {id} {}. Ban duration: {}. Reason: {text}.", arg(0), arg(1)));
            }
            "unban" => out.push(match arg(0) {
                "ip" | "address" => format!("{s} unbanned IP address {}.", arg(1)),
                _ => format!("{s} unbanned player with id {}.", arg(1)),
            }),
            "externallookup" => out.push(format!("{s} requested information about {names}.")),
            "addcandy" => each(&|t| format!("{s} gave {} candy to {t}.", param(0))),
            "bring" if !targets.is_empty() => out.push(format!("{s} brought {players}.")),
            "goto" => out.extend(targets.first().map(|t| format!("{s} teleported themself to player {}.", t.1))),
            "heal" if !targets.is_empty() => out.push(format!("{s} healed {players}.")),
            "kill" if !targets.is_empty() => out.push(format!("{s} administratively killed {players}.")),
            "hp" if !targets.is_empty() => out.push(format!("{s} set health of {players} to {}.", param(0))),
            "maxhp" if !targets.is_empty() => out.push(format!("{s} set maximum health of {players} to {}.", param(0))),
            "setgravity" | "scalechange" if !targets.is_empty() => {
                out.push(format!("{s} used \"{path} ({})\" command on {players}.", rest.join(" ")));
            }
            "disarm" => out.push(format!("{s} administratively disarmed {names}.")),
            "release" => out.push(format!("{s} administratively released {names}.")),
            "cassieadvanced" => out.push(format!("{s} started an advanced cassie announcement: {}.", args.join(" "))),
            "cassie" => out.push(format!("{s} started a cassie announcement: {}.", args.join(" "))),
            "cassie_silent" => out.push(format!("{s} started a silent cassie announcement: {}.", args.join(" "))),
            "clearcassie" => out.push(format!("{s} ran the clearcassie command")),
            "changecolor" if args.len() >= 3 => {
                out.push(format!("{s} changed color of lights in a room to {} {} {} .", arg(0), arg(1), arg(2)));
            }
            "custominfo" | "setname" => {
                let what = if path == "setname" { "nickname" } else { "custom info" };
                let text = rest.join(" ");
                for (id, _) in &targets {
                    let player = format!(
                        "player {} ({})",
                        self.player_id(*id).unwrap_or_default(),
                        self.ra_nick(*id).nick.0.as_deref().unwrap_or_default()
                    );
                    out.push(match text.is_empty() {
                        true => format!("{s} cleared {what} of {player}."),
                        false => format!("{s} set {what} of {player} to \"{text}\"."),
                    });
                }
            }
            "cleareffects" => each(&|t| format!("{s} clear all effects for player {t}.")),
            "effect" => {
                let (ids, _) = self.ra_targets(&args.iter().skip(3).map(String::as_str).collect::<Vec<_>>());
                out.extend(ids.into_iter().map(|id| {
                    let t = self.logged_name(id);
                    format!("{s} applied a status effect {} for player {t}. Intensity: {} - Duration: {}.", arg(0), arg(1), arg(2))
                }));
            }
            "danger" => {
                kind = Type::Misc;
                out.extend(targets.first().map(|t| format!("{s} requested the SCP-1853 danger information of {}.", t.1)));
            }
            "elevator lock" | "elevator unlock" => {
                let verb = if path.ends_with("unlock") { "unlocked" } else { "locked" };
                out.push(match args.get(1) {
                    Some(level) => format!("{s} {verb} level {level} of elevator {}.", arg(0)),
                    None => format!("{s} {verb} elevator {}.", arg(0)),
                });
            }
            "elevator send" => out.push(format!("{s} sent elevator {} to level {}.", arg(0), args.get(1).map_or("next", |l| l))),
            "executeas" => {
                kind = Type::Misc;
                out.extend(targets.first().map(|t| format!("{s} executed the command {} as {}", rest.join(" "), t.1)));
            }
            "forcerole" => {
                module = Module::ClassChange;
                out.extend(targets.iter().map(|(id, t)| format!("{s} changed role of player {t} to {:?}.", self.ra_role(*id))));
            }
            "giveloadout" => {
                module = Module::ClassChange;
                each(&|t| format!("{s} gave {t} the loadout of {}.", param(0)));
            }
            "give" | "removeitem" => {
                for (_, t) in &targets {
                    for item in param(0).split('.').filter_map(|v| v.parse::<i32>().ok()) {
                        let Some(item) = crate::inventory::ItemType::all().find(|t| *t as i32 == item) else {
                            continue;
                        };
                        out.push(match path == "give" {
                            true => format!("{s} gave {item:?} to {t}."),
                            false => format!("{s} removed item {item:?} from {t}."),
                        });
                    }
                }
            }
            "strip" => {
                each(&|t| format!("{s} cleared {t}'s inventory."));
                out.push(format!("{s} ran the STRIP command on {} players.", targets.len()));
            }
            "friendlyfiredetector" => match arg(0).to_ascii_lowercase().as_str() {
                "pause" => out.push(format!("{s} paused Friendly Fire Detector.")),
                "unpause" => out.push(format!("{s} unpaused paused Friendly Fire Detector.")),
                _ => {}
            },
            "infiniteessence" => out.push(format!("{s} set InfiniteEssenceCommand override to {}.", if on { "True" } else { "False" })),
            "longergrapple" => out.push(format!("{s} set LongerGrappleCommand override to {}.", arg(0))),
            "intercom-reset" => {
                kind = Type::Misc;
                out.push(format!("{s} reset the intercom cooldown."));
            }
            "intercom-timeout" => {
                kind = Type::Misc;
                out.push(format!("{s} timed out the intercom speaker."));
            }
            "icom" => {
                kind = Type::Misc;
                let global = targets.first().is_some_and(|t| self.sessions.get(&t.0).is_some_and(|s| s.voice.global));
                out.push(match args.is_empty() {
                    true => format!("{s} toggled global intercom transmission."),
                    false => format!(
                        "{s} {} global intercom transmission for {players}.",
                        if global { "enabled" } else { "disabled" }
                    ),
                });
            }
            "intercomtext" => out.push(match args.is_empty() {
                true => format!("{s} cleared the intercom text."),
                false => format!("{s} set the intercom text to \"{}\".", args.join(" ")),
            }),
            "enkey" => out.extend(targets.first().map(|t| {
                format!("{s} displayed encryption key of {}. THIS SHOULD NOT HAPPEN IF IT'S NOT A TEST! THIS IS A SECURITY RISK!", t.1)
            })),
            "lobbylock" | "roundlock" => {
                let what = if path == "lobbylock" { "lobby" } else { "round" };
                out.push(format!("{s} {} {what} lock.", if on { "enabled" } else { "disabled" }));
            }
            "overcharge" => {
                let zone = Some(arg(0)).filter(|z| !z.is_empty() && !z.eq_ignore_ascii_case("none"));
                out.push(format!("{s} has turned off lights in {} for {} seconds.", zone.unwrap_or("the facility"), arg(1)));
            }
            "playerinventory" => {
                (module, kind) = (Module::DataAccess, Type::Misc);
                out.push(format!("{s} displayed the inventory of player {names}."));
            }
            "setconfig" => out.push(format!("{s} changed server configuration: {}: {}.", arg(0), args.get(1..).unwrap_or_default().join(" "))),
            "remoteconsole" => out.push(format!("{s} executed command as server console: {}.", args.join(" "))),
            "roomtp" => out.push(format!("{s} teleported themself to room {}.", arg(0))),
            "pocketdimension" => out.push(format!("{s} teleported to the Pocket Dimension.")),
            "roundrestart" | "SERVER_EVENT ROUND_RESTART" => out.push(format!("{s} forced round restart.")),
            "forcestart" => out.push(format!("{s} forced round start.")),
            "quit" => out.push(format!("{s} stopped the server.")),
            "redirect" => out.push(format!("{s} redirected all players to port {}.", arg(0))),
            "softrestart" => out.push(format!("{s} performed a soft server restart.")),
            "restartnextround" => out.push(match on {
                true => format!("{s} scheduled server restart after the round end."),
                false => format!("{s} canceled server restart after the round end."),
            }),
            "stopnextround" => {
                match args.first() {
                    Some(port) => out.push(format!("{s} set the server shutdown redirection port to {port}.")),
                    None => out.push(format!("{s} cleared the server shutdown redirection port.")),
                }
                out.push(match on {
                    true => format!("{s} scheduled server stop after the round end."),
                    false => format!("{s} canceled server stop after the round end."),
                });
            }
            "setgroup" => {
                module = Module::Permissions;
                match param(0) {
                    "-1" => each(&|t| format!("{s} removed local group from player {t}.")),
                    group => each(&|t| format!("{s} set local group of player {t} to {group}.")),
                }
            }
            "mute" => each(&|t| format!("{s} muted player {t}.")),
            "unmute" => each(&|t| format!("{s} unmuted player {t}.")),
            "imute" => each(&|t| format!("{s} issued an intercom mute to player {t}.")),
            "iunmute" => each(&|t| format!("{s} revoked an intercom mute of player {t}.")),
            "wave set" => out.push(format!("{s} set {}'s {} to {}.", arg(0), arg(1), arg(2))),
            "wave spawn" => out.push(format!("{s} spawned {}.", arg(0))),
            "wave forcepause" => {
                let state = if response.contains("no longer") { "no longer paused" } else { "now paused" };
                out.push(format!("{s} set {}'s wave timer to {state}.", arg(0)));
            }
            "broadcast" | "clearbroadcasts" | "playerbroadcast" => {
                let list = if path == "playerbroadcast" { &rest } else { &args };
                let flag = list.get(1).filter(|f| list.len() > 2 && ["normal", "truncated", "adminchat"].contains(&f.to_lowercase().as_str()));
                let text = list.get(if flag.is_some() { 2.. } else { 1.. }).unwrap_or_default().join(" ");
                let (time, flag) = (list.first().map_or("", String::as_str), flag.map_or("Normal", String::as_str));
                out.push(match path.as_str() {
                    "clearbroadcasts" => format!("{s} cleared all broadcasts."),
                    "broadcast" => format!("{s} broadcast text \"{text}\". Duration: {time} seconds. Broadcast Flag: {flag}."),
                    _ => format!(
                        "{s} broadcast text \"{text}\" to {} players. Duration: {time} seconds. Affected players: {names}. Broadcast Flag: {flag}.",
                        targets.len()
                    ),
                });
            }
            "cleanup blood" => out.push(format!("{s} has force-cleaned up blood.")),
            "cleanup bulletholes" => out.push(format!("{s} has force-cleaned up bullet holes.")),
            "cleanup corpses" | "cleanup items" => {
                let what = if path.ends_with("items") { "items" } else { "ragdolls" };
                let count: String = response.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
                out.push(format!("{s} has force-cleaned up {count} {what}."));
            }
            "decontamination disable" => out.push(format!("{s} disabled the LCZ decontamination.")),
            "decontamination enable" => out.push(format!("{s} enabled the LCZ decontamination.")),
            "decontamination force" => out.push(format!("{s} forced the LCZ decontamination to begin.")),
            "deadmanswitch force" => out.push(format!("{s} forced the DMS sequence.")),
            "deadmanswitch toggle" => {
                let state = if self.warhead.deadman_force_countdown { "on" } else { "off" };
                out.push(format!("{s} toggled {state} the DMS sequence countdown."));
            }
            "open" | "close" | "lock" | "unlock" | "destroy" | "repair" => {
                out.push(format!("{s} ran {path} on the following door(s): {}", arg(0).to_uppercase()));
            }
            "doortp" => out.push(format!("{s} teleported {players} to door {}.", param(0).trim_end_matches('.'))),
            "lockdown" => {
                let zone = args.first().map_or("None", |z| z);
                let time = args.get(1).map_or(String::new(), |t| format!("for {t} seconds."));
                out.push(format!("{s} has locked down the facility (Filter: {zone}){time}"));
            }
            "dummies destroy" => out.push(match args.is_empty() || targets.is_empty() {
                true => {
                    kind = Type::Misc;
                    format!("{s} has destroyed all dummies.")
                }
                false => format!("{s} administratively destroyed {} dummies.", targets.len()),
            }),
            "dummies spawn" => {
                kind = Type::Misc;
                let nick = if args.is_empty() { "Dummy".into() } else { args.join(" ") };
                out.push(format!("{s} has spawned a dummy with the nickname {nick}."));
            }
            "customkeycard" => each(&|t| format!("{s} created {} and gave it to {t}.", param(0))),
            "SERVER_EVENT TERMINATE_UNCONN" => out.push(format!("{s} terminated unconnected players.")),
            "warhead cancel" | "SERVER_EVENT DETONATION_CANCEL" => out.push(format!("{s} cancelled warhead detonation.")),
            "warhead detonate" | "SERVER_EVENT DETONATION_START" => out.push(format!("{s} started warhead detonation.")),
            "warhead instant" | "SERVER_EVENT DETONATION_INSTANT" => out.push(format!("{s} instantly detonated the warhead.")),
            "warhead enable" => out.push(format!("{s} enabled the warhead.")),
            "warhead disable" => out.push(format!("{s} disabled the warhead.")),
            "warhead lock" => {
                let state = if self.warhead.locked { "locked" } else { "unlocked" };
                out.push(format!("{s} {state} the alpha warhead detonation."));
            }
            "warhead settime" => {
                let unit = if arg(0) == "1" { "second" } else { "seconds" };
                out.push(format!("{s} set remaining time to warhead detonation to {} {unit}.", arg(0)));
            }
            _ if path.starts_with("permissionsmanagement ") => {
                kind = Type::Misc;
                let [group, value] = [arg(0), arg(1)];
                match path.rsplit(' ').next().unwrap_or_default() {
                    "setgroup" => out.push(format!("{s} set server group of {group} to {}.", if value == "-1" { "" } else { value })),
                    "disablecover" => out.push(format!("{s} disabled cover for group {group}.")),
                    "enablecover" => out.push(format!("{s} enabled cover for group {group}.")),
                    "grant" => out.push(format!("{s} granted permission {value} to group {group}.")),
                    "revoke" => out.push(format!("{s} revoked permission {value} to group {group}.")),
                    "setcolor" => out.push(format!("{s} set color of group {group} to {value}.")),
                    _ => {}
                }
            }
            _ => {}
        }
        for text in out {
            self.log(module, kind, &text);
        }
    }
}
