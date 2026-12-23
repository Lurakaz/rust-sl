//! Scp127VoiceLineManagerModule and the Scp127VoiceTriggerBase modules.
use super::{Ctx, ItemType, World};
use crate::{
    roles::{Faction, RoleTypeId as Role},
    voice_lines::{assets, random_item},
};
use sl_core::Server;
use sl_mirror::NetworkWriter;
use std::collections::{HashMap, HashSet};

pub(super) const MANAGER: &str = "Scp127VoiceLineManagerModule";
const OWNER_REGISTERED: u8 = 0;
const PLAY_LINE: u8 = 1;
/// Scp127BadAimVoiceTrigger.MissThreshold.
const MISS_THRESHOLD: f32 = 0.8;
/// Scp127GreetingsVoiceTrigger waits this long for another equip.
const HOLSTER_FRAMES: u8 = 3;

/// VoiceLinePriority.
#[derive(Clone, Copy)]
pub(super) enum Priority {
    Low,
    Normal,
    High,
    VeryHigh,
}

/// The triggers of one instance.
#[derive(Default)]
struct Instance {
    /// Scp127BadAimVoiceTrigger._missedAmmo.
    missed: i32,
    /// Scp127GreetingsVoiceTrigger.
    holster: u8,
    from_locker: Option<f64>,
    new_friendship: bool,
    /// Scp127IdleChatterVoiceTrigger: a stopped timer reads zero.
    idle: Option<f64>,
    next_line: f64,
}

#[derive(Default)]
pub(super) struct Voices {
    /// FriendshipMemory.
    friends: HashMap<u16, HashSet<u32>>,
    /// Scp127VoiceLineCollection._alreadyPlayed.
    played: HashMap<usize, Vec<u8>>,
    instances: HashMap<u16, Instance>,
}

impl Ctx<'_> {
    fn voice(&mut self) -> &mut Instance {
        self.world.inventory.guns.voices.instances.entry(self.serial).or_default()
    }

    /// ServerPlayVoiceLine and ServerSendVoiceLine.
    fn say(&mut self, trigger: &str, line: u8, priority: Priority, owner: bool) {
        let friends = &self.world.inventory.guns.voices.friends;
        if !friends.get(&self.serial).is_some_and(|f| f.contains(&self.id)) {
            return;
        }
        let mut w = NetworkWriter::new();
        w.write_bytes(&[PLAY_LINE, assets().scp127.trigger(trigger), line, priority as u8]);
        if owner {
            // Scp127GreetingsVoiceTrigger.WriteOwner.
            crate::movement::write_hub(self.world, &mut w, Some(self.id));
        }
        self.send(MANAGER, w.as_slice());
        // Scp127IdleChatterVoiceTrigger.ResetIdleTimer.
        let now = self.srv.local_time();
        self.voice().idle = Some(now);
    }
    /// ServerPlayVoiceLineFromCollection.
    fn say_from(&mut self, trigger: &str, collection: usize, priority: Priority, owner: bool) {
        let role = self.world.current_role(self.id).map_or(Role::None, |r| r.role);
        let played = self.world.inventory.guns.voices.played.entry(collection).or_default();
        if let Some(line) = assets().scp127.collections[collection].random(role, played) {
            self.say(trigger, line, priority, owner);
        }
    }

    /// Scp127AnimEventVoiceTrigger.Play.
    pub(super) fn voice_event(&mut self, collection: usize) {
        self.say_from("Scp127AnimEventVoiceTrigger", collection, Priority::Normal, false);
    }

    /// OnAdded of the manager and of the idle chatter.
    pub(super) fn voice_added(&mut self) {
        let mut w = NetworkWriter::new();
        w.write_u8(OWNER_REGISTERED);
        crate::movement::write_hub(self.world, &mut w, Some(self.id));
        self.send(MANAGER, w.as_slice());
        *self.voice() = Instance::default();
        let friends = self.world.inventory.guns.voices.friends.get(&self.serial);
        if friends.is_some_and(|f| f.contains(&self.id)) {
            self.restart_idle();
        }
    }
    /// ReRandomizeTimer.
    fn restart_idle(&mut self) {
        let [min, max] = assets().scp127.idle_minutes;
        let next = f64::from(crate::unity_random::stream().float(min, max) * 60.);
        let now = self.srv.local_time();
        let voice = self.voice();
        (voice.idle, voice.next_line) = (Some(now), next);
    }

    /// OnEquipped of the manager and Scp127GreetingsVoiceTrigger.
    pub(super) fn voice_equipped(&mut self) {
        const TRIGGER: &str = "Scp127GreetingsVoiceTrigger";
        let lines = &assets().scp127;
        if self.world.inventory.guns.voices.friends.entry(self.serial).or_default().insert(self.id) {
            self.voice().new_friendship = true;
            self.restart_idle();
        }
        let now = self.srv.local_time();
        let voice = self.voice();
        if !std::mem::take(&mut voice.new_friendship) {
            self.say_from(TRIGGER, lines.again, Priority::Low, false);
        } else if voice.from_locker.take_if(|t| now - *t < lines.locker_timeout).is_some() {
            self.say_from(TRIGGER, lines.locker, Priority::Normal, false);
        } else {
            self.say_from(TRIGGER, lines.first, Priority::Normal, false);
        }
    }
    pub(super) fn voice_holstered(&mut self) {
        self.voice().holster = HOLSTER_FRAMES;
    }

    /// Scp127BadAimVoiceTrigger.OnFired.
    pub(super) fn voice_fired(&mut self) {
        let empty = self.gun().flags & 15 == 0;
        let threshold = MISS_THRESHOLD * self.capacity() as f32;
        let voice = self.voice();
        voice.missed += 1;
        if empty && voice.missed as f32 >= threshold {
            voice.missed = 0;
            self.say_from("Scp127BadAimVoiceTrigger", assets().scp127.bad_aim, Priority::Normal, false);
        }
    }

    /// Scp127TierManagerModule.ServerOnLevelledUp.
    pub(super) fn voice_rankup(&mut self) {
        self.say_from("Scp127OnRankupVoiceTrigger", assets().scp127.rankup, Priority::High, false);
    }
    /// Scp127TierManagerModule.ServerOnKilled.
    pub(super) fn voice_kill(&mut self, victim: Role) {
        let kill = assets().scp127.kill;
        let played = self.world.inventory.guns.voices.played.entry(kill).or_default();
        if let Some(line) = assets().scp127.collections[kill].random(victim, played) {
            self.say("Scp127OnKillVoiceTrigger", line, Priority::Normal, false);
        }
    }

    /// AlwaysUpdate of the greetings and the idle chatter.
    pub(super) fn update_voice(&mut self) {
        let held = self.world.held_serial(self.id) == self.serial;
        let voice = self.voice();
        if voice.holster > 0 {
            voice.holster = if held { 0 } else { voice.holster - 1 };
            if voice.holster == 0 && !held {
                self.say_from("Scp127GreetingsVoiceTrigger", assets().scp127.holster, Priority::Low, false);
            }
        }
        let now = self.srv.local_time();
        let voice = self.voice();
        if voice.idle.map_or(0., |t| now - t) >= voice.next_line {
            self.restart_idle();
            self.say_from("Scp127IdleChatterVoiceTrigger", assets().scp127.idle, Priority::Normal, false);
        }
    }
}

impl World {
    fn each_scp127(&mut self, srv: &mut Server, owner: Option<u32>, mut f: impl FnMut(&mut Ctx)) {
        let guns = &self.inventory.guns;
        let owned = guns.instances.iter().filter(|(_, i)| owner.is_none_or(|o| i.owner == o));
        let mut serials: Vec<(u16, u32)> = owned.map(|(&s, i)| (s, i.owner)).collect();
        serials.retain(|(s, _)| guns.by_serial.get(s).is_some_and(|g| g.kind == ItemType::GunSCP127));
        serials.sort_unstable();
        for (serial, id) in serials {
            f(&mut self.firearm_ctx(srv, id, serial).unwrap());
        }
    }

    /// Scp127GreetingsVoiceTrigger.ServerOnPickedUp inside a Locker.
    pub(in crate::inventory) fn scp127_from_locker(&mut self, srv: &mut Server, id: u32, serial: u16) {
        if let Some(mut c) = self.firearm_ctx(srv, id, serial) {
            c.voice().from_locker = Some(c.srv.local_time());
            self.server_select_item(srv, id, serial);
        }
    }
    /// Scp127GreetingsVoiceTrigger.OnRemoved with a pickup.
    pub(super) fn voice_dropped(&mut self, srv: &mut Server, id: u32, serial: u16) {
        if let Some(mut c) = self.firearm_ctx(srv, id, serial) {
            c.say_from("Scp127GreetingsVoiceTrigger", assets().scp127.dropped, Priority::Normal, true);
        }
    }
    /// Scp127BadAimVoiceTrigger.OnDamaged.
    pub(super) fn voice_damaged(&mut self, serial: u16) {
        if let Some(voice) = self.inventory.guns.voices.instances.get_mut(&serial) {
            voice.missed = 0;
        }
    }
    /// Scp127OnDieVoiceTrigger, then the friendship reset.
    pub(super) fn voice_player_died(&mut self, srv: &mut Server, id: u32) {
        self.each_scp127(srv, Some(id), |c| {
            c.say_from("Scp127OnDieVoiceTrigger", assets().scp127.died, Priority::VeryHigh, false);
        });
        for friends in self.inventory.guns.voices.friends.values_mut() {
            friends.remove(&id);
        }
    }
    pub(super) fn voice_removed(&mut self, serial: u16) {
        self.inventory.guns.voices.instances.remove(&serial);
    }

    /// Scp127SpawnWaveVoiceTrigger.OnFinishedPlaying.
    pub(crate) fn scp127_wave_announced(&mut self, srv: &mut Server, faction: Faction) {
        let waves = &assets().scp127.waves;
        if let Some(&(_, lines)) = waves.iter().find(|w| w.0 == faction as u8) {
            self.each_scp127(srv, None, |c| {
                c.say_from("Scp127SpawnWaveVoiceTrigger", lines, Priority::Normal, false);
            });
        }
    }
    /// Scp127TerminationCommentaryVoiceTrigger.OnFinishedPlaying.
    pub(crate) fn scp127_termination_announced(&mut self, srv: &mut Server, victim: Role) {
        let commentary = &assets().scp127.termination;
        if let Some((_, lines)) = commentary.iter().find(|c| c.0 == victim as i8) {
            self.each_scp127(srv, None, |c| {
                if let Some(line) = random_item(lines) {
                    c.say("Scp127TerminationCommentaryVoiceTrigger", line, Priority::Normal, false);
                }
            });
        }
    }
}
