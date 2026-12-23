//! Voice line assets shared by SCP-127 and SCP-953, and RepeatPreventer.
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

/// Scp127VoiceLineCollection. Lines are Scp127VoiceLinesTranslation values.
#[derive(Deserialize)]
pub(crate) struct Collection {
    /// Roles, AllowTeam, AllowGeneric and Lines.
    roles: Vec<(Vec<i8>, bool, bool, Vec<u8>)>,
    /// Teams, AllowGeneric and Lines.
    teams: Vec<(Vec<u8>, bool, Vec<u8>)>,
    generic: Vec<u8>,
    /// AvoidRepetition.
    unique: bool,
}
impl Collection {
    /// TryGetRandom; `played` is _alreadyPlayed.
    pub fn random(&self, role: crate::roles::RoleTypeId, played: &mut Vec<u8>) -> Option<u8> {
        let mut lines = Vec::new();
        let (mut team, mut generic, mut found) = (false, false, false);
        for (_, t, g, l) in self.roles.iter().filter(|r| r.0.contains(&(role as i8))) {
            (team, generic, found) = (team | t, generic | g, true);
            lines.extend(l);
        }
        if team || !found {
            for (_, g, l) in self.teams.iter().filter(|t| t.0.contains(&(role.team() as u8))) {
                (generic, found) = (generic | g, true);
                lines.extend(l);
            }
        }
        if generic || !found {
            lines.extend(&self.generic);
        }
        if self.unique {
            let unplayed: Vec<u8> = lines.iter().copied().filter(|l| !played.contains(l)).collect();
            if let Some(line) = random_item(&unplayed) {
                played.push(line);
                return Some(line);
            }
            played.clear();
        }
        random_item(&lines)
    }
}

/// TryGetRandomItem.
pub(crate) fn random_item<T: Copy>(items: &[T]) -> Option<T> {
    (!items.is_empty()).then(|| items[crate::unity_random::stream().index(items.len())])
}

/// The voice triggers of the SCP-127 prefab; numbers index `collections`.
#[derive(Deserialize)]
pub(crate) struct Scp127 {
    triggers: Vec<String>,
    pub collections: Vec<Collection>,
    pub bad_aim: usize,
    pub first: usize,
    pub locker: usize,
    pub again: usize,
    pub holster: usize,
    pub dropped: usize,
    pub locker_timeout: f64,
    pub idle: usize,
    pub idle_minutes: [f32; 2],
    pub died: usize,
    pub kill: usize,
    pub rankup: usize,
    /// Faction and collection.
    pub waves: Vec<(u8, usize)>,
    pub termination: Vec<(i8, Vec<u8>)>,
}
impl Scp127 {
    /// Position in Scp127VoiceLineManagerModule._foundTriggers.
    pub fn trigger(&self, name: &str) -> u8 {
        self.triggers.iter().position(|t| t == name).unwrap() as u8
    }
}

/// Scp953KillHumanTrigger.KillVoiceLineCandidate.
#[derive(Deserialize)]
pub(crate) struct Candidate {
    pub lines: Vec<u16>,
    pub prevent: f32,
    pub conditions: u8,
    pub items: Vec<i32>,
    pub roles: Vec<i8>,
    pub teams: Vec<u8>,
}

/// The voice triggers of SCP-953. Lines are VoiceLineBase.Index values.
#[derive(Deserialize)]
pub(crate) struct Scp953 {
    triggers: Vec<String>,
    /// Scp953VoiceLinePrevalidator._globalCooldown.
    pub cooldown: f32,
    /// RepeatPreventionCount and the length of each take.
    pub lines: Vec<(i32, Vec<f32>)>,
    pub ntf: Vec<u16>,
    pub termination: Vec<u16>,
    pub warhead: Vec<u16>,
    pub grapple: Vec<u16>,
    pub kill: Vec<Candidate>,
    /// TestVoiceLineTrigger._voiceLines and _delay.
    pub test: Vec<u16>,
    pub test_delay: f32,
    pub spawn_delay: f32,
    pub spawn: Vec<u16>,
    /// Scp953TeammateInteractionTrigger: role and lines.
    pub teammates: Vec<(i8, Vec<u16>)>,
    pub radius: f32,
    pub damage_cooldown: f64,
    pub speed: [f32; 2],
    pub invalidation: f32,
    /// DamagedAnimation.
    pub health_threshold: f32,
    pub health: Vec<u16>,
    pub hume: Vec<u16>,
    pub generic: Vec<u16>,
}
impl Scp953 {
    pub fn trigger(&self, name: &str) -> u8 {
        self.triggers.iter().position(|t| t == name).unwrap() as u8
    }
}

#[derive(Deserialize)]
pub(crate) struct Assets {
    pub scp127: Scp127,
    pub scp953: Scp953,
}
pub(crate) fn assets() -> &'static Assets {
    static DATA: OnceLock<Assets> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../../../data/voice_lines.json")).unwrap())
}

/// RepeatPreventer over a list of distinct items.
#[derive(Default)]
struct Preventer {
    history: Vec<Option<usize>>,
    clock: usize,
    ready: bool,
}
impl Preventer {
    /// GetRandomIndex; `count` is negative for CalculateRepeatPreventerCount.
    fn next(&mut self, items: usize, count: i32) -> usize {
        if !self.ready {
            let last = items - 1;
            let count = match usize::try_from(count) {
                Ok(count) => count,
                Err(_) => ((1. - 0.6 * 0.95f32.powi(last as i32)) * last as f32).ceil() as usize,
            };
            *self = Self { history: vec![None; count.min(last)], clock: 0, ready: true };
        }
        let mut random = crate::unity_random::stream();
        if self.history.is_empty() {
            return random.index(items);
        }
        let available: Vec<usize> = (0..items).filter(|&i| !self.history.contains(&Some(i))).collect();
        let item = available[random.index(available.len())];
        let slot = self.clock % self.history.len();
        self.history[slot] = Some(item);
        self.clock += 1;
        item
    }
}

/// The preventers of each MultiTakeVoiceLine and of each list of lines.
#[derive(Default)]
pub(crate) struct Preventers {
    takes: HashMap<u16, Preventer>,
    /// By first line; no two lists start with the same one.
    lists: HashMap<u16, Preventer>,
}
impl Preventers {
    pub fn take(&mut self, line: u16) -> u8 {
        let (count, takes) = &assets().scp953.lines[usize::from(line)];
        self.takes.entry(line).or_default().next(takes.len(), *count) as u8
    }
    pub fn line(&mut self, lines: &[u16]) -> u16 {
        lines[self.lists.entry(lines[0]).or_default().next(lines.len(), -1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preventers_never_repeat_the_recent_items() {
        // CalculateRepeatPreventerCount for 1, 2, 3 and 6 items.
        for (items, history) in [(1, 0), (2, 1), (3, 1), (6, 3)] {
            let mut p = Preventer::default();
            let picks: Vec<usize> = (0..40).map(|_| p.next(items, -1)).collect();
            assert_eq!(p.history.len(), history, "{items}");
            for w in picks.windows(history + 1).filter(|_| history > 0) {
                assert!(!w[..history].contains(&w[history]), "{picks:?}");
            }
        }
    }

    #[test]
    fn collections_prefer_the_role_then_the_team_and_play_everything_once() {
        use crate::roles::RoleTypeId as Role;
        let v = &assets().scp127;
        let mut played = Vec::new();
        // "ScpKilledZombie" lines answer SCP-049-2 only.
        let zombie = v.collections[v.kill].random(Role::Scp0492, &mut played).unwrap();
        assert!((139..=145).contains(&zombie));
        let first = &v.collections[v.first];
        let mut lines: Vec<u8> = (0..6).filter_map(|_| first.random(Role::ClassD, &mut played)).collect();
        lines.sort_unstable();
        assert_eq!(lines, [75, 76, 77, 78, 79, 80]);
        assert_eq!(v.trigger("Scp127AnimEventVoiceTrigger"), 0);
    }
}
