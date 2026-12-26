//! The held firearm: its animator, the modules every firearm shares (equipper,
//! reloaders, aiming, inspector, audio) and AutomaticActionModule.
use super::{
    animator::{Animator, Call, Fired},
    autosync, canonical, disruptor, extras, pump, revolver, Ctx, Definition, Gun, World, AUTO, CYLINDER,
    DISRUPTOR, DOUBLE, EQUIP, MAG, MODE, PUMP, TIERS,
};
use crate::{
    blockers::blocked::ITEM_PRIMARY_ACTION,
    movement::ballistics::{Buckshot as Pellets, Bullet, Pattern, Shot},
};
use serde::Deserialize;
use sl_core::{Server, RELIABLE};
use sl_mirror::{NetworkReader, NetworkWriter};
use std::collections::VecDeque;

pub(super) const ADS: &str = "LinearAdsModule";
pub(super) const AUDIO: &str = "AudioModule";
pub(super) const GRIP: &str = "GripControllerModule";
pub(super) const INSPECTOR: &str = "SimpleInspectorModule";
pub(super) const TRIGGER: &str = "SimpleTriggerModule";
pub(super) const RELOAD: &str = "AnimationTriggerReloaderModule";
pub(super) const RELOAD_TOGGLE: &str = "AnimationToggleableReloaderModule";
pub(super) const RELOAD_CLIP: &str = "RevolverClipReloaderModule";
pub(super) const ROULETTE: &str = "RevolverRouletteModule";
/// MixerChannel.DefaultSfx, MixerChannel.Weapons and MixerChannel.NoDucking.
pub(super) const SFX: u8 = 0;
pub(super) const WEAPONS: u8 = 2;
pub(super) const NO_DUCKING: u8 = 4;
/// AudioModule.NearRange and AudioModule.MidRange.
const QUIET: f32 = 5.;
const NORMAL: f32 = 12.;
pub(super) const COCKED: u8 = 16;
pub(super) const LOCKED: u8 = 32;
/// FullAutoShotsQueue.NetworkShootRequestTimeout.
pub(super) const REQUEST_TIMEOUT: f64 = 0.22f32 as f64;
/// The animator and the modules step at the server tick rate.
const STEPS: f32 = 60.;

#[derive(Deserialize)]
pub(super) struct Automatic {
    rate: f32,
    chamber: u8,
    locks: bool,
    open: bool,
    /// BoltTravelTime.
    pub travel: f32,
}

#[derive(Deserialize)]
pub(super) struct Hitscan {
    damage: f32,
    penetration: f32,
    full: f32,
    falloff: f32,
    inaccuracy: f32,
    #[serde(default)]
    barrels: Vec<[f32; 4]>,
}

/// BuckshotHitreg. AttachmentDependentHitreg enables it for `attachments`;
/// the list is empty on firearms that only shoot buckshot.
#[derive(Deserialize)]
pub(super) struct Buckshot {
    hit: Hitscan,
    pattern: Pattern,
    attachments: Vec<u8>,
}

/// AudioModule clip registry: gunshot definitions (ClipId, MinChamberedRounds,
/// MaxChamberedRounds, registered RandomSounds) and the dry fire clip.
#[derive(Deserialize)]
pub(super) struct Audio {
    pub range: f32,
    pub shots: Vec<(i32, u8, u8, Vec<u8>)>,
    pub dry: Option<u8>,
    /// DoubleActionModule: double action, cocking and decocking clips.
    pub double: Option<[u8; 3]>,
    /// DisruptorAudioModule clips of the single and rapid modes.
    pub disruptor: Option<[u8; 8]>,
}

/// AnimatorStateSetterModule: exposed attachment slots and parameters.
#[derive(Deserialize)]
pub(super) struct Exposed {
    slots: Vec<u8>,
    params: Vec<u8>,
    role: bool,
}

/// FullAutoRateLimiter.
#[derive(Default)]
pub(super) struct Limiter {
    remaining: f32,
    was_ready: bool,
}
impl Limiter {
    pub fn ready(&self) -> bool {
        self.remaining <= 0.
    }
    pub fn update(&mut self, dt: f32) {
        self.was_ready = self.ready();
        if !self.was_ready {
            self.remaining -= dt;
        }
    }
    pub fn trigger(&mut self, cooldown: f32) {
        if self.was_ready {
            self.remaining = cooldown;
        } else {
            self.remaining += cooldown;
        }
    }
}

/// SubsequentShotsCounter.
#[derive(Default)]
struct Counter {
    shots: f32,
    sustain: f32,
    decay: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub time: f64,
    reserve: u8,
    version: u8,
    pub shot: Shot,
}

/// Firearm instance state that OnHolstered resets.
pub(super) struct Equipped {
    pub(super) anim: Animator,
    pub(super) limiter: Limiter,
    /// FullAutoShotsQueue._queuedShots.
    pub(super) pending: VecDeque<Request>,
    pub(super) disruptor: disruptor::Action,
    pub(super) pump: pump::State,
    pub(super) double: revolver::State,
    /// EventBasedEquipperModule.IsEquipped.
    pub(super) ready: bool,
    /// AnimatorReloaderModuleBase.IsReloading and IsUnloading.
    pub(super) reloading: bool,
    pub(super) unloading: bool,
    /// AnimatorReloaderModuleBase._targetLayer.
    layer: Option<usize>,
    /// AnimationToggleableReloaderModule._postCancelLimiter.
    cancel: f32,
    /// LinearAdsModule._userInput, AdsTarget and AdsAmount.
    aim: bool,
    target: bool,
    ads: f32,
    /// DisruptorAdsModule._preventAds.
    prevent_ads: bool,
    shots: Counter,
    /// SimpleInspectorModule.DisplayInspecting and _idleElapsed.
    pub(super) inspecting: bool,
    idle: f32,
    /// Scp127TierManagerModule._remainingInterval.
    interval: f32,
}

impl Definition {
    /// LinearAdsModule: hip and aiming inaccuracy, then the transition time.
    fn ads(&self) -> [f32; 3] {
        let [hip, ads, time] = match self.category {
            1 => [1.7, 0.25, 0.2],
            2 => [1.1, 0.11, 0.2],
            3 => [1.7, 0.17, 0.28],
            4 => [1.77, 0.07, 0.25],
            5 => [2.2, 0.13, 0.2],
            6 => [1.2, 0.2, 0.18],
            _ => [2., 0.17, 0.2],
        };
        // DisruptorAdsModule._inaccuracyScale.
        let scale = if self.audio.as_ref().is_some_and(|a| a.disruptor.is_some()) { 0.01 } else { 1. };
        [hip * scale, ads * scale, time]
    }
}

impl Ctx<'_> {
    fn response(&mut self, request: Request) {
        let gun = self.gun();
        let [lo, hi] = ((i32::from(request.reserve) - gun.stored()) as i16).to_le_bytes();
        self.private(AUTO, &[2, request.version, u8::from(gun.flags & COCKED != 0), lo, hi]);
    }
    /// AutomaticActionModule.ServerResync.
    fn resync_action(&mut self) {
        let flags = self.gun().flags;
        self.send(AUTO, &[1, flags]);
    }
    /// AutomaticActionModule.ServerCycleAction.
    fn cycle(&mut self) {
        let Some(action) = &self.def.action else {
            return;
        };
        if action.open {
            self.edit().flags |= COCKED;
        } else {
            let gun = self.gun();
            let chambered = gun.flags & 15;
            let take = i32::from(action.chamber - chambered.min(action.chamber)).min(gun.stored());
            let chambered = chambered + take as u8;
            self.modify_mag(-take);
            let locked = chambered == 0 && action.locks && self.gun().mag > 0;
            self.edit().flags = COCKED | chambered | if locked { LOCKED } else { 0 };
        }
        self.resync_action();
    }

    /// IActionModule.DisplayCyclicRate.
    pub(super) fn rate(&self) -> f32 {
        let rate = self.param(4);
        if let Some(action) = &self.def.action {
            self.scp127_rate().unwrap_or(action.rate) * rate
        } else if let Some(double) = &self.def.double {
            1. / (double.time / self.param(23) + double.cooldown / rate)
        } else {
            1.
        }
    }

    /// The enabled HitscanHitregModuleBase. The buckshot of an enabled attachment replaces
    /// the single bullet.
    fn hitscan(&self) -> Option<(&'static Hitscan, Option<&'static Buckshot>)> {
        let code = self.gun().code;
        let on = |a: &u8| code & (1 << a) != 0;
        let buckshot = self.def.buckshot.as_ref().filter(|b| b.attachments.is_empty() || b.attachments.iter().any(on));
        Some((buckshot.map(|b| &b.hit).or(self.def.hit.as_ref())?, buckshot))
    }
    /// HitscanHitregModuleBase.BasePenetration.
    pub(super) fn base_penetration(&self) -> Option<f32> {
        let (hit, _) = self.hitscan()?;
        Some(self.scp127_stats().map_or(hit.penetration, |s| s[1]))
    }
    /// The bullet of HitscanHitregModuleBase.Fire.
    pub(super) fn bullet(&self, state: &Equipped, count: u8) -> Option<Bullet<'static>> {
        let (def, gun) = (self.def, self.gun());
        let (h, buckshot) = self.hitscan()?;
        let [damage, _, inaccuracy] = self.scp127_stats().unwrap_or([h.damage, h.penetration, h.inaccuracy]);
        Some(Bullet {
            beam: None,
            buckshot: buckshot.map(|b| {
                let mut enabled = def.attachments.iter().enumerate().filter(|(i, _)| gun.code & (1 << i) != 0);
                let pattern = enabled.find_map(|(_, a)| a.pattern.as_ref()).unwrap_or(&b.pattern);
                Pellets {
                    pattern,
                    randomness: 1. - (1. - pattern.randomness).clamp(0., 1.) * self.param(18),
                    scale: pattern.scale * self.param(17),
                }
            }),
            impact: self.impact(),
            // DeathTranslations.Scp127Bullets.
            reason: def.scp127.is_some().then_some(super::scp127::TRANSLATION),
            weapon: gun.kind as i8,
            ammo: def.ammo() as i8,
            damage: damage * self.param(2),
            penetration: self.base_penetration()? * self.param(3),
            full: h.full,
            falloff: h.falloff,
            inaccuracy: inaccuracy * self.param(7) + self.inaccuracy(state),
            running: self.running(),
            count,
            barrels: &h.barrels,
        })
    }
    /// LinearAdsModule.Inaccuracy and SubsequentShotsInaccuracyModule.Inaccuracy.
    pub(super) fn inaccuracy(&self, state: &Equipped) -> f32 {
        let [hip, ads, _] = self.def.ads();
        let (hip, ads) = (hip * self.param(8), ads * self.param(9));
        let aim = hip + (ads - hip) * state.ads + (1. - (2. * state.ads - 1.).powi(4)) * 3.;
        let Some(modifier) = self.def.subsequent else {
            return aim;
        };
        let (deviation, start, end) = match self.def.category {
            1 => (0.4, 0., 5.),
            2 => (0.4, 0., 2.),
            3 => (0.4, 5., 18.),
            4 => (0.35, 2., 15.),
            5 => (0.56, 3., 12.),
            _ => (1., 1., 10.),
        };
        aim + modifier * deviation * ((state.shots.shots.ceil() - start) / (end - start)).clamp(0., 1.)
    }
    /// MovementInaccuracyModule.TargetRunningInaccuracy.
    pub(super) fn running(&self) -> f32 {
        let (def, code) = (self.def, self.gun().code);
        let [min, max] = def.running.unwrap_or_default();
        let size = (def.fraction(code, def.weight, |a| a.weight) + def.fraction(code, def.length, |a| a.length)) * 0.5;
        (min + (max - min) * size) * self.param(22)
    }

    /// AudioModule.ServerSendToNearbyPlayers.
    pub(super) fn play(&mut self, clip: u8, channel: u8, range: f32, pitch: f32) {
        let gun = self.gun();
        self.world.firearm_audio(self.srv, self.id, gun, clip, channel, range, pitch);
    }
    pub(super) fn play_quiet(&mut self, clip: u8, pitch: f32) {
        self.play(clip, SFX, QUIET, pitch);
    }
    pub(super) fn play_normal(&mut self, clip: u8, pitch: f32) {
        self.play(clip, SFX, NORMAL, pitch);
    }
    /// AudioModule.PlayGunshot.
    pub(super) fn play_gunshot(&mut self, clip: u8) {
        let range = self.def.audio.as_ref().map_or(0., |a| a.range) * self.param(11);
        self.play(clip, WEAPONS, range, 1.);
    }
    pub(super) fn play_dry(&mut self) {
        if let Some(clip) = self.def.audio.as_ref().and_then(|a| a.dry) {
            self.play_normal(clip, 1.);
        }
    }
    /// AutomaticActionModule.PlayFire.
    fn play_fire(&mut self, chambers: u8) {
        let Some(audio) = &self.def.audio else {
            return;
        };
        let clip = self.param(15) as i32;
        let found = audio.shots.iter().find(|s| s.0 == clip && (s.1..=s.2).contains(&chambers));
        let Some(sounds) = found.map(|s| &s.3).filter(|s| !s.is_empty()) else {
            return;
        };
        self.play_gunshot(sounds[crate::unity_random::stream().index(sounds.len())]);
    }
}

impl Equipped {
    /// Firearm.OnEquipped of every module, in subcomponent order.
    /// LinearAdsModule.AdsTarget.
    pub(super) fn ads_target(&self) -> bool {
        self.target
    }
    pub(super) fn equip(c: &mut Ctx) -> Self {
        let def = c.def;
        let mut state = Self {
            anim: Animator::new(&def.animator),
            limiter: Limiter::default(),
            pending: VecDeque::new(),
            disruptor: Default::default(),
            pump: Default::default(),
            double: Default::default(),
            ready: false,
            reloading: false,
            unloading: false,
            layer: None,
            cancel: 0.,
            aim: false,
            target: false,
            ads: 0.,
            prevent_ads: false,
            shots: Counter::default(),
            inspecting: false,
            idle: 0.,
            interval: def.scp127.as_ref().map_or(0., |s| s.interval),
        };
        for (sync, module) in def.modules.iter().enumerate() {
            match canonical(module) {
                PUMP => c.resync_pump(),
                DOUBLE => {
                    let header = if c.gun().hammer { 1 } else { 2 };
                    c.send(DOUBLE, &[header]);
                }
                CYLINDER => c.resync_cylinder(),
                MAG => c.send_mag(),
                EQUIP => {
                    let gun = c.gun();
                    if def.randomize {
                        let seed = gun.seed.unwrap_or(gun.serial);
                        state.anim.set("Random", crate::layout::Random::new(seed.into()).double() as f32);
                    }
                    if gun.first {
                        state.anim.set("FirstTimePickup", 1.);
                    }
                }
                extras::SPECTATOR => c.spectator_equipped(&state.anim),
                super::REFLEX => c.reflex_equipped(sync as u8),
                "Scp127HumeModule" => c.scp127_equipped(),
                super::voice::MANAGER => c.voice_equipped(),
                _ => {}
            }
        }
        state
    }

    /// IAdsModule.AdsAmount.
    pub(super) fn ads_amount(&self) -> f32 {
        self.ads
    }

    /// OnHolstered of every module, in subcomponent order.
    pub(super) fn holster(mut self, c: &mut Ctx) {
        for module in &c.def.modules {
            match canonical(module) {
                AUTO if c.gun().mag == 0 => {
                    c.edit().flags &= !LOCKED;
                    c.resync_action();
                }
                RELOAD | RELOAD_TOGGLE | RELOAD_CLIP => {
                    if self.reloading || self.unloading {
                        self.stop_reload(c);
                    }
                    let owner = c.id;
                    c.world.inventory.armor_dirty.push(owner);
                    self.double.return_withheld(c);
                }
                ADS if self.target => c.send(ADS, &[]),
                INSPECTOR => c.send(INSPECTOR, &[0]),
                GRIP => c.send(GRIP, &[0]),
                EQUIP => {
                    c.update_seed();
                    if c.gun().first {
                        c.edit().first = false;
                        c.send(EQUIP, &[2]);
                    }
                }
                "Scp127HumeModule" => c.scp127_holstered(),
                super::voice::MANAGER => c.voice_holstered(),
                _ => {}
            }
        }
    }

    /// IBusyIndicatorModule.IsBusy of the module.
    pub(super) fn module_busy(&self, c: &Ctx, module: &str) -> bool {
        match module {
            AUTO => !self.limiter.ready() || !self.pending.is_empty(),
            PUMP => !self.limiter.ready() || !self.pending.is_empty() || !self.pump.idle(),
            DOUBLE => !self.limiter.ready() || self.double.cocking || self.double.pull.is_some(),
            DISRUPTOR => self.disruptor.firing() || c.gun().reload_required,
            RELOAD | RELOAD_TOGGLE | RELOAD_CLIP => self.reloading || self.unloading,
            ROULETTE => self.double.spinning,
            EQUIP => !self.ready,
            _ => false,
        }
    }
    /// ModulesUtils.AnyModuleBusy: SyncId of the first busy module.
    pub(super) fn busy(&self, c: &Ctx, except: &str) -> Option<u8> {
        let mut modules = c.def.modules.iter().map(|m| canonical(m));
        modules.position(|m| m != except && self.module_busy(c, m)).map(|i| i as u8)
    }

    /// Subcomponent commands that need the firearm in hand.
    pub(super) fn command(&mut self, c: &mut Ctx, module: &'static str, data: &[u8]) {
        let primary = !c.blocked(ITEM_PRIMARY_ACTION);
        let first = data.first().copied();
        match module {
            AUTO => {
                if let (true, &[0, reserve, version, ref rest @ ..]) = (primary, data) {
                    self.enqueue(c, rest, reserve, version);
                }
            }
            PUMP if primary => self.enqueue(c, data, 0, 0),
            DOUBLE if primary => self.double_command(c, data),
            DISRUPTOR if primary => self.disruptor_command(c, data),
            ADS => {
                let aiming = first.is_some_and(|b| b != 0);
                if std::mem::replace(&mut self.aim, aiming) != aiming {
                    let (player, item, _) = c.handles();
                    tell!(c.world, c.srv, PlayerAimed { player, item, aiming });
                }
            }
            RELOAD | RELOAD_TOGGLE | RELOAD_CLIP => {
                if let Some(header) = first {
                    self.reload_command(c, module, header);
                }
            }
            ROULETTE => self.spin(c),
            INSPECTOR => {
                if self.can_inspect(c) && c.world.may_inspect(c.srv, c.id, c.serial) {
                    self.set_inspecting(c, true);
                }
            }
            TRIGGER => {
                if let Some(held) = first {
                    c.send(TRIGGER, &[u8::from(held != 0)]);
                    let now = c.srv.local_time();
                    c.world.achievements.trigger(c.serial, held != 0, now);
                }
            }
            MODE => {
                if let Some(single) = first {
                    c.edit().single_shot = single != 0;
                    c.others(MODE, &[u8::from(single != 0)]);
                }
            }
            _ => {}
        }
    }
    pub(super) fn enqueue(&mut self, c: &mut Ctx, data: &[u8], reserve: u8, version: u8) {
        if let Some(shot) = c.world.read_shot(c.srv, c.id, &mut NetworkReader::new(data)) {
            let time = c.srv.local_time();
            self.pending.push_back(Request { time, reserve, version, shot });
        }
    }

    /// IReloadUnloadValidatorModule.ValidateReload and ValidateUnload.
    fn validate(&self, c: &mut Ctx, unload: bool) -> bool {
        if c.param(21) > 0. || c.world.effects_prevent_reload(c.srv, c.id) || c.blocked(ITEM_PRIMARY_ACTION) {
            return false;
        }
        let gun = c.gun();
        if c.def.scp127.is_some() {
            // Scp127ActionModule allows a reload that chambers the magazine.
            return !unload && gun.flags & 15 == 0 && gun.stored() > 0;
        }
        if unload {
            gun.stored() > 0 || gun.chambers.iter().any(|&s| s != 0) || gun.barrels.is_some_and(|b| b.0 > 0)
        } else {
            gun.stored() < c.capacity() && c.inventory_ammo() > 0
        }
    }

    /// AnimatorReloaderModuleBase.ServerProcessCmd.
    fn reload_command(&mut self, c: &mut Ctx, module: &'static str, header: u8) {
        if module == RELOAD_TOGGLE {
            match header {
                0 | 1 if self.cancel > 0. => return,
                2 => {
                    c.send(module, &[4, 1]);
                    self.stop_animations();
                    return;
                }
                _ => {}
            }
        }
        if header > 1 {
            return;
        }
        let unload = header == 1;
        let (player, item, _) = c.handles();
        let ready = self.validate(c, unload) && self.busy(c, "").is_none();
        let allowed = ready
            && if unload {
                allowed!(c.world, c.srv, PlayerUnloading { player, item })
            } else {
                allowed!(c.world, c.srv, PlayerReloading { player, item })
            };
        if !allowed {
            c.private(module, &[3]);
            if !self.reloading && !self.unloading {
                c.send(module, &[2]);
                self.reload_stopped(module);
            }
            return;
        }
        if c.def.reload_random {
            let random = crate::unity_random::stream().int(0, 256) as u8;
            c.send(module, &[header, random]);
            self.anim.set("Random", f32::from(random) / 255.);
        } else {
            c.send(module, &[header]);
        }
        (self.reloading, self.unloading, self.layer) = (!unload, unload, None);
        let name = if unload { "Unload" } else { "Reload" };
        match module {
            RELOAD_TOGGLE => {
                self.anim.set(name, 1.);
                self.anim.trigger("StartReloadOrUnload");
                c.send_loadable();
            }
            RELOAD_CLIP if c.gun().hammer => self.decock(c, Some(name)),
            _ => self.anim.trigger(name),
        }
    }
    fn stop_animations(&mut self) {
        self.anim.set("Reload", 0.);
        self.anim.set("Unload", 0.);
    }
    /// OnStopReloadingAndUnloading, raised by the Stop RPC.
    fn reload_stopped(&mut self, module: &str) {
        (self.reloading, self.unloading, self.layer) = (false, false, None);
        if module == RELOAD_TOGGLE {
            self.stop_animations();
            if self.cancel <= 0. {
                self.cancel = 0.7;
            }
        }
    }
    /// AnimatorReloaderModuleBase.StopReloadingAndUnloading.
    fn stop_reload(&mut self, c: &mut Ctx) {
        let mut modules = c.def.modules.iter();
        if let Some(module) = modules.find(|m| matches!(m.as_str(), RELOAD | RELOAD_TOGGLE | RELOAD_CLIP)) {
            let (player, item, _) = c.handles();
            if self.reloading {
                tell!(c.world, c.srv, PlayerReloaded { player, item });
            }
            if self.unloading {
                tell!(c.world, c.srv, PlayerUnloaded { player, item });
            }
            c.send(module, &[2]);
            self.reload_stopped(module);
        }
    }
    /// AnimatorReloaderModuleBase.DetectEnd.
    fn detect_reload_end(&mut self, c: &mut Ctx) {
        if !self.reloading && !self.unloading {
            return;
        }
        match self.layer {
            Some(layer) if self.anim.tag(layer) != super::animator::Tag::Reload => self.stop_reload(c),
            Some(_) => {}
            None => self.layer = self.anim.reload_layer(),
        }
    }

    /// SimpleInspectorModule.ValidateStart.
    pub(super) fn can_inspect(&self, c: &Ctx) -> bool {
        let empty = c.gun().stored() == 0 && c.gun().total() == 0;
        c.def.modules.iter().all(|m| match canonical(m) {
            module @ (AUTO | PUMP) => empty || !self.module_busy(c, module),
            DOUBLE if empty => !self.double.cocking,
            ADS => self.ads == 0.,
            module => !self.module_busy(c, module),
        })
    }
    /// SimpleInspectorModule.SetInspecting.
    fn set_inspecting(&mut self, c: &mut Ctx, on: bool) {
        self.idle = 0.;
        if on && !self.inspecting {
            self.anim.trigger("StartInspect");
        }
        self.inspecting = on;
        self.anim.set("Inspect", on.into());
        c.send(INSPECTOR, &[on.into()]);
    }
    fn update_inspector(&mut self, c: &mut Ctx, dt: f32) {
        let valid = self.can_inspect(c);
        // MaxTransitionTime.
        if self.inspecting && (!valid || self.idle >= 0.365 && self.anim.inspect_idle()) {
            self.set_inspecting(c, false);
        }
        self.idle = if valid { self.idle + dt } else { 0. };
    }

    /// LinearAdsModule.EquipUpdate and AllowAds.
    fn update_ads(&mut self, c: &mut Ctx, dt: f32) {
        self.ads = (self.ads + c.gun().ads_speed * if self.target { dt } else { -dt }).clamp(0., 1.);
        let reloading = self.reloading || self.unloading || c.gun().reload_required;
        let target = self.aim && self.ready && !reloading && !self.double.spinning && !self.prevent_ads;
        let speed = c.param(16) / c.def.ads()[2];
        if target != self.target || speed != c.gun().ads_speed {
            self.target = target;
            c.edit().ads_speed = speed;
            c.send(ADS, &if target { speed } else { -speed }.to_le_bytes());
        }
    }

    /// The Animator parameters written by EquipUpdate of every module.
    fn expose(&mut self, c: &Ctx) {
        let (def, gun) = (c.def, c.gun());
        let anim = &mut self.anim;
        if def.action.is_some() {
            anim.set("IsCocked", (gun.flags & COCKED != 0).into());
            anim.set("IsBoltLocked", (gun.flags & LOCKED != 0).into());
            anim.set("ChamberedAmmo", (gun.flags & 15).into());
            anim.set("PredictedActionAmmo", gun.stored() as f32);
        }
        if def.magazine.is_some() {
            anim.set("MagazineAmmo", gun.stored() as f32);
            anim.set("IsMagInserted", (gun.mag > 0).into());
        }
        if let Some((chambered, cocked)) = gun.barrels {
            anim.set("ChamberedAmmo", chambered.into());
            anim.set("CockedHammers", cocked.into());
        }
        if def.pump.is_some() {
            anim.set("LoadableAmmo", gun.loadable as f32);
        }
        if def.cylinder.is_some() {
            anim.set("IsCocked", gun.hammer.into());
            anim.set("IsUnloaded", gun.chambers.iter().all(|&s| s == 0).into());
        }
        if def.audio.as_ref().is_some_and(|a| a.disruptor.is_some()) {
            anim.set("Reload", gun.reload_required.into());
        }
        for &param in &def.exposed.params {
            let name = match param {
                4 => "FireRateMultiplier",
                10 => "DrawSpeedMultiplier",
                _ => "ReloadSpeedMultiplier",
            };
            anim.set(name, c.param(param));
        }
        for &slot in &def.exposed.slots {
            let mut index = -1.;
            for (i, _) in def.attachments.iter().enumerate().filter(|(_, a)| a.slot == slot) {
                index += 1.;
                if gun.code & (1 << i) != 0 {
                    break;
                }
            }
            if index >= 0. {
                anim.set(["AmmunitionId", "StockId", "StabilityId"][usize::from(slot) - 4], index);
            }
        }
        if def.exposed.role {
            anim.set("RoleId", c.world.current_role(c.id).map_or(-1., |r| f32::from(r.role as i8)));
        }
    }

    /// EquipUpdate, Animator.Update and the late updates of one server frame.
    pub(super) fn update(&mut self, c: &mut Ctx, dt: f32) {
        let steps = (dt * STEPS - 0.01).ceil().max(1.);
        for _ in 0..steps as usize {
            self.step(c, dt / steps);
            if !c.held() {
                return;
            }
        }
    }
    fn step(&mut self, c: &mut Ctx, dt: f32) {
        self.cancel -= dt;
        self.limiter.update(dt);
        let def = c.def;
        if def.action.is_some() {
            self.update_automatic(c);
        } else if def.pump.is_some() {
            self.update_pump(c, dt);
        } else if def.double.is_none() {
            self.update_disruptor(c, dt);
        }
        if !c.held() {
            return;
        }
        self.detect_reload_end(c);
        if def.pump.is_some() {
            let loadable = (c.capacity() - c.gun().stored()).min(c.inventory_ammo());
            if c.gun().loadable != loadable {
                c.edit().loadable = loadable;
                c.send_loadable();
            }
        }
        self.double.send_withheld(c);
        self.expose(c);
        self.update_ads(c, dt);
        self.update_inspector(c, dt);
        if def.index(TIERS).is_some() {
            self.interval = c.passive_exp(self.interval, dt);
        }
        // SubsequentShotsInaccuracyModule.Update.
        let counter = &mut self.shots;
        if counter.sustain > 0. {
            counter.sustain -= dt;
        } else {
            counter.shots = (counter.shots - counter.decay * dt).max(0.);
        }
        self.anim.update(dt);
        for fired in self.anim.events() {
            self.invoke(c, &fired);
            if !c.held() {
                return;
            }
        }
        // CylinderAmmoModule.LateUpdate.
        if std::mem::take(&mut self.double.dirty) {
            c.resync_cylinder();
        }
    }

    /// The persistent calls of a FirearmEvent.
    fn invoke(&mut self, c: &mut Ctx, fired: &Fired) {
        match fired.call {
            Call::Equip => self.ready = true,
            Call::ServerCycleAction => c.cycle(),
            Call::ServerRemoveMagazine => {
                let stored = c.gun().stored();
                c.add_ammo(stored);
                c.edit().mag = 0;
                c.send_mag();
            }
            Call::ServerInsertMagazine => c.insert_magazine(),
            Call::ServerInsertEmptyMagazine => {
                c.edit().mag = c.gun().mag.max(1);
                c.send_mag();
            }
            Call::ServerLoadAmmoFromInventory => c.load_from_inventory(fired.arg),
            Call::ServerUnloadChambered => {
                let chambered = c.gun().flags & 15;
                c.add_ammo(chambered.into());
                c.edit().flags &= !15;
                c.resync_action();
            }
            Call::ServerLockBolt => {
                c.edit().flags |= LOCKED;
                c.resync_action();
            }
            Call::StopReloadingAndUnloading => {
                if !fired.continues {
                    self.stop_reload(c);
                }
            }
            Call::Pump => c.pump(),
            Call::UnloadAllChambers => {
                let live = c.gun().live();
                c.edit().chambers = Default::default();
                c.add_ammo(live);
                self.double.dirty = true;
            }
            Call::RotateCylinder => {
                c.rotate_cylinder(fired.arg);
                self.double.dirty = true;
            }
            Call::ServerWithholdAmmo => self.double.withhold(c),
            Call::InsertAmmoFromClip => self.double.insert_withheld(c),
            Call::SetCocked => c.set_hammer(fired.arg != 0),
            Call::OnCockingAnimComplete => self.double.cocking = false,
            Call::OnDecockingAnimComplete => {
                self.double.cocking = false;
                if let Some(next) = self.double.after.take() {
                    self.anim.trigger(next);
                }
            }
            Call::ServerRandomize => {
                let max = c.capacity();
                c.rotate_cylinder(crate::unity_random::stream().int(0, max));
                self.double.dirty = true;
            }
            Call::EndSpin => self.double.spinning = false,
            Call::SkipFrames => self.anim.update(fired.frame * fired.arg as f32),
            Call::ServerDropClutter => c.drop_clutter(fired.arg as usize, self.ready),
            Call::PlayNormal => c.play_normal(fired.arg as u8, fired.param_speed),
            Call::PlayQuiet => c.play_quiet(fired.arg as u8, fired.param_speed),
            Call::EndShootingAnimation => {
                self.disruptor.stop();
                c.edit().reload_required = true;
                self.anim.trigger("StartReloadOrUnload");
                c.send(DISRUPTOR, &[0]);
            }
            Call::FinishReloading => {
                self.disruptor.dropped_battery = false;
                c.edit().reload_required = false;
                c.send(DISRUPTOR, &[1]);
            }
            Call::ServerDropBatteryConditionally => {
                if !std::mem::replace(&mut self.disruptor.dropped_battery, true) {
                    c.drop_clutter(0, self.ready);
                }
            }
            Call::EnableGripLayer => c.send(GRIP, &[1]),
            Call::DisableGripLayer => c.send(GRIP, &[0]),
            Call::ForceExitAds => self.prevent_ads = true,
            Call::ServerDestroyItem => c.destroy_disruptor(),
            // Only viewmodels read the ready flags of attachments.
            Call::SetAttachmentReady => {}
            Call::Play => c.voice_event(fired.arg as usize),
        }
    }

    /// AutomaticActionModule.UpdateServer.
    fn update_automatic(&mut self, c: &mut Ctx) {
        while self.limiter.ready() {
            let Some(request) = self.pending.pop_front() else {
                return;
            };
            if c.srv.local_time() - request.time >= REQUEST_TIMEOUT {
                c.response(request);
                c.private(AUTO, &[6, 1, 0]);
                continue;
            }
            let gun = c.gun();
            let rejection = if gun.flags & COCKED == 0 {
                Some((3, 0))
            } else if gun.flags & LOCKED != 0 {
                Some((4, 0))
            } else {
                self.busy(c, AUTO).map(|module| (2, module))
            };
            if let Some((reason, code)) = rejection {
                c.private(AUTO, &[6, reason, code]);
                return;
            }
            let action = c.def.action.as_ref().unwrap();
            let count = if action.open {
                gun.stored().min(action.chamber.into()) as u8
            } else {
                gun.flags & 15
            };
            if count > 0 {
                if !c.may_shoot() {
                    return;
                }
                if c.world.shot_valid(&request.shot) {
                    self.shoot(c, &request.shot, count);
                }
                c.tell_shot();
            } else {
                if !c.may_dry_fire() {
                    return;
                }
                c.edit().flags &= !COCKED;
                self.fire_animation("DryFire");
                c.play_dry();
                c.resync_action();
                c.send(AUTO, &[4]);
                c.tell_dry_fired();
            }
            if c.held() {
                c.response(request);
            }
            return;
        }
    }
    /// AutomaticActionModule.ServerShoot.
    fn shoot(&mut self, c: &mut Ctx, shot: &Shot, count: u8) {
        if c.consumes() {
            if c.def.action.as_ref().unwrap().open {
                c.modify_mag(-i32::from(count));
            } else {
                c.edit().flags &= !15;
            }
        }
        self.limiter.trigger(1. / c.rate());
        c.others(AUTO, &[3, count]);
        self.fire_animation("Fire");
        self.anim.trigger("ReleaseHammer");
        c.play_fire(count);
        c.cycle();
        self.fire(c, shot, count);
        self.record_shots(c, count);
    }
    /// IHitregModule.Fire with its ServerOnFired subscribers.
    pub(super) fn fire(&mut self, c: &mut Ctx, shot: &Shot, count: u8) {
        if let Some(bullet) = c.bullet(self, count) {
            c.world.hitscan(c.srv, c.id, shot, bullet);
        }
        c.scp127_fired();
        for _ in 0..count {
            c.burn();
        }
    }
    /// SubsequentShotsCounter.OnShot.
    pub(super) fn record_shots(&mut self, c: &Ctx, count: u8) {
        let counter = &mut self.shots;
        counter.shots = counter.shots.ceil() + f32::from(count);
        counter.decay = counter.shots / 0.4;
        counter.sustain = 1. / c.rate() + 0.1;
    }
    /// PlayFireAnims.
    pub(super) fn fire_animation(&mut self, trigger: &str) {
        self.anim.set("Random", crate::unity_random::stream().value());
        self.anim.trigger(trigger);
    }
}

impl World {
    #[allow(clippy::too_many_arguments)]
    fn firearm_audio(
        &mut self,
        srv: &mut Server,
        id: u32,
        gun: Gun,
        clip: u8,
        channel: u8,
        range: f32,
        pitch: f32,
    ) {
        let Some(module) = super::definition(gun.kind).and_then(|d| d.index(AUDIO)) else {
            return;
        };
        if !self.movement.active(id) {
            return;
        }
        let Some(own) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let max = (range + 20.) * (range + 20.);
        let pitch = (((pitch - 0.3) / (3. - 0.3)).clamp(0., 1.) * 255.).round_ties_even() as u8;
        let mut receivers: Vec<u32> = self.sessions.keys().copied().filter(|&r| r != id).collect();
        receivers.sort_unstable();
        for receiver in receivers {
            let conn = self.sessions[&receiver].conn;
            if !srv.connection(conn).is_some_and(|c| c.is_ready) {
                continue;
            }
            let fpc = self.movement.active(receiver);
            if fpc {
                let pos = srv.identity(receiver).unwrap().position;
                let d: f32 = pos.iter().zip(own).map(|(a, b)| (a - b).powi(2)).sum();
                if d > max {
                    continue;
                }
            }
            // Every ICustomVisibilityRole is an FPC role.
            let visible = !fpc || self.validate_visibility(srv, receiver, id).0;
            let mut w = NetworkWriter::new();
            w.write_u8(clip);
            w.write_u8(channel);
            w.write_u16((range * 20.).round().clamp(0., 65535.) as u16);
            w.write_u8(pitch);
            if !visible {
                self.layout.relative(own, 0.).unwrap_or_default().write_position(&mut w);
            }
            let msg = autosync(gun.serial, gun.kind, module, w.as_slice());
            srv.send_bytes(conn, msg.as_slice(), RELIABLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        inventory::{firearms::definition, ItemType, AUTOSYNC}, movement::ballistics::INDICATOR, roles::RoleTypeId as Role,
        stats::StatId, test_support::Lobby,
    };

    #[tokio::test]
    async fn disruptor_autosync_charges_and_consumes_one_cell_per_burst() {
        for (single, left) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
            let (mut l, a, b) = guard().await;
            let kind = ItemType::ParticleDisruptor;
            let serial = l.world.server_add_item_reason(&mut l.server, a, kind,
                crate::inventory::AddReason::AdminCommand, 0).unwrap();
            l.world.cmd_select_item(&mut l.server, a, serial);
            l.world.update_firearms(&mut l.server, &[a], 1.);
            assert_eq!(l.world.inventory.guns.by_serial[&serial].mag, 6);
            l.world.inventory.guns.by_serial.get_mut(&serial).unwrap().mag = left + 2;
            for _ in 0..2 {
                l.world.process_autosync(&mut l.server, a, serial, kind as u8, &[0, 6, single]);
            }
            assert_eq!(l.world.inventory.guns.by_serial[&serial].mag, left + 1);
            let mut shot = vec![0, 7];
            shot.extend_from_slice(&request(0)[4..]);
            l.world.process_autosync(&mut l.server, a, serial, kind as u8, &shot);
            let charge = if single == 1 { 2.5 } else { 1. };
            l.world.update_firearms(&mut l.server, &[a], charge - 0.01);
            assert!(!l.world.is_dead(b));
            l.world.update_firearms(&mut l.server, &[a], 0.02);
            assert!(l.world.is_dead(b));
            assert!(!l.world.disruptor_allow_holster(serial));
            l.world.update_firearms(&mut l.server, &[a], 4.);
            // EndShootingAnimation, or ServerDestroyItem after the last shot.
            assert_eq!(l.world.inventory(a).unwrap().items.get(serial).is_none(), left == 0);
            assert_eq!(l.world.inventory.guns.active.contains_key(&serial), left > 0);
        }
    }

    fn request(predicted: u8) -> Vec<u8> {
        // SyncId, CmdShoot, predicted magazine, correction version, waypoint
        // and coordinates, relative quaternion, null hub and default position.
        let mut payload = vec![0, 0, predicted, 9, 32, 0, 0, 0, 0, 0, 0];
        payload.extend([0; 12]);
        payload.extend(1f32.to_le_bytes());
        payload.extend([0, 0]);
        payload
    }
    async fn guard() -> (Lobby, u32, u32) {
        let mut l = Lobby::new(
            2,
            sl_config::GameConfig {
                spawn_protect_enabled: false,
                ..Default::default()
            },
        )
        .await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::FacilityGuard);
        l.set_role(b, Role::ClassD);
        let [x, y, z] = l.server.identity(a).unwrap().position;
        l.server.identity_mut(b).unwrap().position = [x, y + 0.55, z + 2.];
        l.world.process_autosync(&mut l.server, a, 2, 23, &[6]);
        l.world.cmd_select_item(&mut l.server, a, 2);
        l.drain();
        (l, a, b)
    }

    #[tokio::test]
    async fn chamber_events_shot_correction_damage_and_reload() {
        let (mut l, a, b) = guard().await;
        l.world.update_firearms(&mut l.server, &[a], 0.63);
        assert_eq!(l.world.inventory.guns.by_serial[&2].flags, 0);
        l.world.update_firearms(&mut l.server, &[a], 0.08);
        assert_eq!(l.world.inventory.guns.by_serial[&2].flags, 17);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 30);
        l.world.update_firearms(&mut l.server, &[a], 0.5);
        l.drain();
        let hp = l.world.stats(b).unwrap().cur(StatId::Health);
        l.world
            .process_autosync(&mut l.server, a, 2, 23, &request(27));
        l.world.update_firearms(&mut l.server, &[a], 0.02);
        let gun = l.world.inventory.guns.by_serial[&2];
        assert_eq!((gun.mag, gun.flags), (29, 17));
        let damage = hp - l.world.stats(b).unwrap().cur(StatId::Health);
        assert!((damage - 22.3).abs() < 0.001, "{damage}");
        // The tracer and the blood come from ImpactEffectsModule (index 9).
        let sent = |l: &mut Lobby, id| {
            let (impacts, rest): (Vec<_>, Vec<_>) = l.outgoing(id, AUTOSYNC).into_iter().partition(|m| m[6] == 9);
            assert_eq!(impacts.iter().map(|m| m[7]).collect::<Vec<_>>(), [1, 3]);
            rest
        };
        let owner = sent(&mut l, a);
        assert_eq!(owner.len(), 3);
        assert_eq!(&owner[0][2..], &[2, 0, 23, 7, 11, 2, 0, 29, 0, 0, 0]);
        assert_eq!(&owner[1][2..], &[2, 0, 23, 3, 0, 1, 17]);
        assert_eq!(&owner[2][2..], &[2, 0, 23, 6, 0, 2, 9, 1, 255, 255]);
        let remote = sent(&mut l, b);
        assert_eq!(remote.len(), 4);
        assert_eq!(&remote[0][2..], &[2, 0, 23, 3, 0, 3, 1]);
        // AudioModule (index 4): gunshot clip 1 on the Weapons channel, 60 m, pitch 1.
        assert_eq!(&remote[1][2..], &[2, 0, 23, 6, 4, 1, 2, 176, 4, 66]);
        assert!(l.outgoing(a, AUTOSYNC).is_empty());
        l.world
            .process_autosync(&mut l.server, a, 2, 23, &request(27));
        l.world.update_firearms(&mut l.server, &[a], 0.04);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 29);
        l.world.update_firearms(&mut l.server, &[a], 0.06);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 28);
        assert_eq!(l.outgoing(b, INDICATOR)[0][2], 22);
        l.world.update_firearms(&mut l.server, &[a], 0.1);
        l.world.process_autosync(&mut l.server, a, 2, 23, &[1, 0]);
        l.world.update_firearms(&mut l.server, &[a], 0.8);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 0);
        assert_eq!(
            l.world.inventory(a).unwrap().cur_ammo(ItemType::Ammo9x19),
            57
        );
        l.world.update_firearms(&mut l.server, &[a], 3.);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 31);
        assert_eq!(
            l.world.inventory(a).unwrap().cur_ammo(ItemType::Ammo9x19),
            27
        );
        assert!(!l.world.inventory.guns.active[&2].reloading);
    }

    #[tokio::test]
    async fn reject_early_invalid_stale_and_holstered_shots() {
        let (mut l, a, b) = guard().await;
        let hp = l.world.stats(b).unwrap().cur(StatId::Health);
        l.world
            .process_autosync(&mut l.server, a, 2, 23, &request(29));
        l.world.update_firearms(&mut l.server, &[a], 0.1);
        assert!(l
            .outgoing(a, AUTOSYNC)
            .iter()
            .any(|v| v[2..] == [2, 0, 23, 4, 0, 6, 3, 0]));
        l.world.update_firearms(&mut l.server, &[a], 1.2);
        l.drain();
        for len in 0..request(0).len() {
            l.world
                .process_autosync(&mut l.server, a, 2, 23, &request(0)[..len]);
        }
        let mut invalid = request(29);
        invalid[11..15].copy_from_slice(&f32::NAN.to_le_bytes());
        l.world.process_autosync(&mut l.server, a, 2, 23, &invalid);
        assert!(l.world.inventory.guns.active[&2].pending.is_empty());
        l.world
            .process_autosync(&mut l.server, a, 2, 23, &request(29));
        l.world.inventory.guns.active.get_mut(&2).unwrap().pending[0].time -= 0.22;
        l.world.update_firearms(&mut l.server, &[a], 0.02);
        let messages = l.outgoing(a, AUTOSYNC);
        assert_eq!(&messages[1][2..], &[2, 0, 23, 4, 0, 6, 1, 0]);
        l.world.cmd_select_item(&mut l.server, a, 0);
        l.world
            .process_autosync(&mut l.server, a, 2, 23, &request(29));
        l.world.update_firearms(&mut l.server, &[a], 0.2);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), hp);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 30);
    }

    #[test]
    fn open_bolt_and_multibarrel_magazine_sizes_match_the_prefabs() {
        let logicer = definition(ItemType::GunLogicer).unwrap();
        assert!(logicer.action.as_ref().unwrap().open);
        assert_eq!(logicer.capacity(logicer.validate(0)), 100);
        let com = definition(ItemType::GunCom45).unwrap();
        assert_eq!(com.action.as_ref().unwrap().chamber, 3);
        assert_eq!(com.hit.as_ref().unwrap().barrels.len(), 3);
    }

    #[tokio::test]
    async fn unclaimed_target_rewinds_to_the_shooters_batch() {
        let (mut l, a, b) = guard().await;
        l.world.update_firearms(&mut l.server, &[a], 1.4);
        l.world.record_traces(&l.server);
        let conn = l.conn(a);
        let now = l.server.local_time();
        let c = l.server.connection_mut(conn).unwrap();
        c.last_time_snapshot = Some((50., now));
        c.remote_time_stamp = 49.9;
        let mut current = l.server.identity(b).unwrap().position;
        current[0] += 2.;
        l.server.identity_mut(b).unwrap().position = current;
        let hp = l.world.stats(b).unwrap().cur(StatId::Health);
        l.world.process_autosync(&mut l.server, a, 2, 23, &request(28));
        l.world.update_firearms(&mut l.server, &[a], 0.1);
        assert!(l.world.stats(b).unwrap().cur(StatId::Health) < hp);
        assert_eq!(l.server.identity(b).unwrap().position, current);
    }

    #[tokio::test]
    async fn primary_target_rewinds_without_teleporting_and_cannot_be_hit_through_walls() {
        use rapier3d::prelude::{ColliderBuilder, Vector};
        let (mut l, a, b) = guard().await;
        l.world.update_firearms(&mut l.server, &[a], 1.4);
        l.world.record_traces(&l.server);
        let mut msg = request(28);
        msg.truncate(msg.len() - 2);
        msg.push(u8::try_from(l.world.player_id(b).unwrap()).unwrap());
        msg.extend([32, 0, 0, 141, 0, 0, 2]);
        let mut current = l.server.identity(b).unwrap().position;
        current[0] += 4.;
        l.server.identity_mut(b).unwrap().position = current;
        let hp = l.world.stats(b).unwrap().cur(StatId::Health);
        l.world.process_autosync(&mut l.server, a, 2, 23, &msg);
        l.world.update_firearms(&mut l.server, &[a], 0.1);
        let after = l.world.stats(b).unwrap().cur(StatId::Health);
        assert!((hp - after - 22.3).abs() < 0.001);
        assert_eq!(l.server.identity(b).unwrap().position, current);
        let scene = &mut l.world.layout.scene;
        scene.colliders.insert(
            ColliderBuilder::cuboid(2., 2., 0.1)
                .translation(Vector::from(l.server.identity(a).unwrap().position) + Vector::z())
                .user_data(crate::layout::geometry::DEFAULT_LAYER),
        );
        scene.queries.update(&scene.colliders);
        l.world.process_autosync(&mut l.server, a, 2, 23, &msg);
        l.world.update_firearms(&mut l.server, &[a], 0.1);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), after);
        assert_eq!(l.world.inventory.guns.by_serial[&2].mag, 28);
    }

    #[tokio::test]
    async fn ads_and_lethal_fire_use_spectator_and_ragdoll_flow() {
        let (mut l, a, b) = guard().await;
        l.world.update_firearms(&mut l.server, &[a], 1.4);
        l.drain();
        l.world.process_autosync(&mut l.server, a, 2, 23, &[10, 1]);
        l.world.update_firearms(&mut l.server, &[a], 0.3);
        let messages = l.outgoing(b, AUTOSYNC);
        let mut expected = vec![2, 0, 23, 5, 10];
        expected.extend((1f32 / 0.28).to_le_bytes());
        assert_eq!(&messages[0][2..], expected);
        for i in 0..5 {
            l.world
                .process_autosync(&mut l.server, a, 2, 23, &request(28 - i));
            l.world.update_firearms(&mut l.server, &[a], 0.1);
        }
        assert_eq!(l.world.current_role(b).unwrap().role, Role::Spectator);
    }
}
