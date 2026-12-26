//! PumpActionModule and the ammo sync of AnimationToggleableReloaderModule.
use super::{
    action::{Equipped, Limiter, REQUEST_TIMEOUT},
    Ctx, PUMP,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Settings {
    /// _numberOfBarrels and _baseShotsPerTriggerPull.
    barrels: u8,
    shots: u8,
    /// _basePumpingDuration and _baseCooldownAfterShot.
    pumping: f32,
    pub cooldown: f32,
}

#[derive(Default)]
pub(super) struct State {
    /// _pumpingScheduled, _pumpingDelayTimer and _pumpingRemaining.
    scheduled: bool,
    delay: Limiter,
    remaining: Limiter,
}
impl State {
    /// PumpIdle.
    pub fn idle(&self) -> bool {
        self.remaining.ready() && !self.scheduled
    }
}

impl Ctx<'_> {
    /// PumpActionModule.ServerResync.
    pub(super) fn resync_pump(&mut self) {
        let (chambered, cocked) = *self.edit().barrels.get_or_insert((0, 0));
        self.send(PUMP, &[0, chambered, cocked]);
    }
    /// PumpActionModule.Pump.
    pub(super) fn pump(&mut self) {
        let barrels = self.def.pump.as_ref().unwrap().barrels;
        if !self.consumes() {
            self.edit().barrels = Some((barrels, barrels));
            self.resync_pump();
            return;
        }
        let chambered = self.gun().barrels.map_or(0, |b| b.0);
        if chambered > 0 {
            self.add_ammo(chambered.into());
        }
        let chambered = self.gun().stored().min(barrels.into());
        self.edit().barrels = Some((chambered as u8, barrels));
        self.resync_pump();
        self.modify_mag(-chambered);
    }
    /// AnimationToggleableReloaderModule.ServerSendLoadableAmmo.
    pub(super) fn send_loadable(&mut self) {
        let loadable = self.gun().loadable.clamp(0, 255) as u8;
        self.send("AnimationToggleableReloaderModule", &[4, 0, loadable]);
    }
}

impl Equipped {
    /// PumpActionModule.EquipUpdate and UpdateServer.
    pub(super) fn update_pump(&mut self, c: &mut Ctx, dt: f32) {
        let settings = c.def.pump.as_ref().unwrap();
        if self.pump.idle() && self.busy(c, PUMP).is_none() {
            while self.limiter.ready() {
                let Some(request) = self.pending.pop_front() else {
                    break;
                };
                if c.srv.local_time() - request.time < REQUEST_TIMEOUT {
                    if c.world.shot_valid(&request.shot) {
                        self.pull_trigger(c, settings, &request.shot);
                    }
                    break;
                }
            }
        }
        self.pump.delay.update(dt);
        self.pump.remaining.update(dt);
        if self.pump.scheduled && self.pump.delay.ready() {
            self.anim.trigger("Pump");
            self.pump.scheduled = false;
            self.pump.remaining.trigger(settings.pumping / c.param(4));
        }
    }

    /// PumpActionModule.ServerProcessShot and PullTrigger.
    fn pull_trigger(&mut self, c: &mut Ctx, settings: &Settings, shot: &crate::movement::ballistics::Shot) {
        let cooldown = settings.cooldown / c.param(4);
        let (mut chambered, mut cocked) = c.gun().barrels.unwrap_or_default();
        let pulls = (f32::from(settings.shots) * c.param(19)).round_ties_even().min(cocked.into()) as u8;
        cocked -= pulls;
        let fired = pulls.min(chambered);
        if !(if fired > 0 { c.may_shoot() } else { c.may_dry_fire() }) {
            return;
        }
        for _ in 0..fired {
            chambered -= 1;
            let clips = &c.def.audio.as_ref().unwrap().shots[0].3;
            c.play_gunshot(clips[usize::from(chambered) % clips.len()]);
        }
        for _ in fired..pulls {
            c.play_dry();
        }
        c.edit().barrels = Some((chambered, cocked));
        if cocked == 0 && (!c.consumes() || c.gun().stored() != 0) {
            // SchedulePumping.
            self.pump.scheduled = true;
            self.pump.delay.trigger(f32::from(fired) * cooldown);
            c.send(PUMP, &[3, fired]);
        }
        c.resync_pump();
        if fired == 0 {
            c.tell_dry_fired();
            return;
        }
        self.limiter.trigger(cooldown);
        let mut ids = vec![2];
        ids.extend((0..fired).rev().map(|i| chambered + i));
        c.others(PUMP, &ids);
        for _ in 0..fired {
            self.fire(c, shot, 1);
        }
        c.tell_shot();
    }
}
