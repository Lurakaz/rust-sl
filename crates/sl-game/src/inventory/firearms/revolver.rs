//! The revolver: DoubleActionModule, CylinderAmmoModule,
//! RevolverClipReloaderModule and RevolverRouletteModule.
use super::{action::Equipped, Ctx, Gun, CYLINDER, DOUBLE};
use crate::movement::ballistics::Shot;
use serde::Deserialize;
use sl_mirror::NetworkReader;

/// The largest cylinder is the 7 round one.
pub(super) const CHAMBERS: usize = 8;
/// CylinderAmmoModule.ChamberState.
const LIVE: u8 = 1;
const DISCHARGED: u8 = 2;

#[derive(Deserialize)]
pub(super) struct Settings {
    /// _baseDoubleActionTime and _basePostShotCooldown.
    pub time: f32,
    pub cooldown: f32,
}

#[derive(Deserialize)]
pub(super) struct Cylinder {
    pub capacity: i32,
    pub ammo: i32,
    /// _ammoInsertionOffset.
    offset: usize,
}

#[derive(Default)]
pub(super) struct State {
    /// DoubleActionModule._cockingBusy and _afterDecockTrigger.
    pub cocking: bool,
    pub after: Option<&'static str>,
    /// DoubleActionModule._serverPullTokenUsed.
    pulled: bool,
    /// TriggerPull._pullEndTime while IsPulling. Only a dummy pulls here.
    pub pull: Option<f64>,
    /// RevolverRouletteModule._busy.
    pub spinning: bool,
    /// CylinderAmmoModule._needsResyncing.
    pub dirty: bool,
    /// RevolverClipReloaderModule._serverWithheld and _withheldDirty.
    withheld: i32,
    withheld_dirty: bool,
}
impl State {
    /// RevolverClipReloaderModule.ServerResetWithheldAmmo.
    pub fn return_withheld(&mut self, c: &mut Ctx) {
        if self.withheld > 0 {
            c.add_ammo(self.withheld);
            self.withheld = 0;
            self.withheld_dirty = true;
        }
    }
    /// RevolverClipReloaderModule.ServerWithholdAmmo.
    pub fn withhold(&mut self, c: &mut Ctx) {
        self.return_withheld(c);
        self.withheld = c.inventory_ammo().min(c.capacity());
        self.withheld_dirty = true;
        c.add_ammo(-self.withheld);
    }
    /// RevolverClipReloaderModule.InsertAmmoFromClip.
    pub fn insert_withheld(&mut self, c: &mut Ctx) {
        let amount = self.withheld.min(c.capacity());
        c.modify_cylinder(amount);
        self.dirty = true;
        self.withheld -= amount;
        self.withheld_dirty = true;
        self.return_withheld(c);
    }
    pub fn send_withheld(&mut self, c: &mut Ctx) {
        if std::mem::take(&mut self.withheld_dirty) {
            c.send("RevolverClipReloaderModule", &[4, self.withheld as u8]);
        }
    }
}

impl Gun {
    /// CylinderAmmoModule.AmmoStored.
    pub(super) fn live(&self) -> i32 {
        self.chambers.iter().filter(|&&s| s == LIVE).count() as i32
    }
    /// CylinderAmmoModule.ServerPrepareNewChambers.
    pub(super) fn fill_cylinder(&mut self, max: i32) {
        self.cached = self.cached.max(max as u8);
        self.chambers[..max as usize].fill(LIVE);
    }
    /// CylinderAmmoModule.ServerWriteChambers: four 2-bit states per byte,
    /// without the empty tail.
    pub(super) fn send_cylinder(&self, world: &crate::World, srv: &mut sl_core::Server) {
        self.send(world, srv, CYLINDER, &self.cylinder_bytes());
    }
    pub(super) fn cylinder_bytes(&self) -> Vec<u8> {
        let used = self.chambers.iter().rposition(|&s| s != 0).map_or(1, |i| i + 1);
        let mut bytes: Vec<u8> =
            self.chambers[..used].chunks(4).map(|c| c.iter().rev().fold(0, |b, s| b << 2 | s)).collect();
        if used % 4 != 0 && bytes.last() == Some(&0) {
            bytes.pop();
        }
        bytes
    }
}

impl Ctx<'_> {
    /// CylinderAmmoModule.ServerResync.
    pub(super) fn resync_cylinder(&mut self) {
        let max = self.capacity() as u8;
        let gun = self.edit();
        gun.cached = gun.cached.max(max);
        let bytes = gun.cylinder_bytes();
        self.send(CYLINDER, &bytes);
    }
    /// CylinderAmmoModule.ModifyAmmo with a positive amount.
    pub(super) fn modify_cylinder(&mut self, mut amount: i32) {
        let max = self.capacity() as usize;
        let offset = self.def.cylinder.as_ref().unwrap().offset;
        let gun = self.edit();
        for i in 0..max {
            let chamber = &mut gun.chambers[(i + offset) % max];
            if amount > 0 && *chamber != LIVE {
                *chamber = LIVE;
                amount -= 1;
            }
        }
    }
    /// CylinderAmmoModule.OnAttachmentsApplied with another AmmoMax.
    pub(super) fn resize_cylinder(&mut self, max: i32) {
        if self.gun().cached == 0 {
            return;
        }
        let live = self.gun().live();
        self.edit().chambers = Default::default();
        if live > max {
            self.add_ammo(live - max);
        }
        self.modify_cylinder(live);
        self.resync_cylinder();
    }
    /// CylinderAmmoModule.RotateCylinder.
    pub(super) fn rotate_cylinder(&mut self, rotations: i32) {
        let max = self.capacity();
        self.edit().chambers[..max as usize].rotate_left(rotations.rem_euclid(max) as usize);
    }
    /// DoubleActionModule.Cocked.
    pub(super) fn set_hammer(&mut self, cocked: bool) {
        self.edit().hammer = cocked;
        self.send(DOUBLE, &[if cocked { 1 } else { 2 }]);
    }
    fn double_clip(&self, index: usize) -> u8 {
        self.def.audio.as_ref().and_then(|a| a.double).unwrap()[index]
    }
}

impl Equipped {
    /// DoubleActionModule.ServerProcessCmd.
    pub(super) fn double_command(&mut self, c: &mut Ctx, data: &[u8]) {
        let settings = c.def.double.as_ref().unwrap();
        match data {
            [6, shot @ ..] => {
                if let Some(shot) = c.world.read_shot(c.srv, c.id, &mut NetworkReader::new(shot)) {
                    self.double_fire(c, settings, Some(&shot));
                }
                if c.held() {
                    self.double.dirty = false;
                    c.resync_cylinder();
                }
            }
            [7, ..] if !self.double.pulled => {
                self.double.pulled = true;
                c.play_quiet(c.double_clip(0), 1.);
                let target = c.srv.local_time() + f64::from(settings.time / c.param(23));
                let mut message = vec![7];
                message.extend(target.to_le_bytes());
                c.send(DOUBLE, &message);
            }
            [8, ..] if self.busy(c, DOUBLE).is_none() && !c.gun().hammer && !self.double.cocking => {
                c.send(DOUBLE, &[8]);
                // TriggerCocking.
                c.play_normal(c.double_clip(1), 1.);
                self.double.cocking = true;
                self.anim.trigger("Cock");
            }
            _ => {}
        }
    }
    /// DoubleActionModule.TriggerDecocking.
    pub(super) fn decock(&mut self, c: &mut Ctx, next: Option<&'static str>) {
        c.play_quiet(c.double_clip(2), 1.);
        self.double.cocking = true;
        self.double.after = next;
        self.anim.trigger("DeCock");
    }

    /// DoubleActionModule.Fire. The module of a dummy calls it without the
    /// shot, and FireLive throws on that null reader: false here.
    pub(super) fn double_fire(&mut self, c: &mut Ctx, settings: &Settings, shot: Option<&Shot>) -> bool {
        if !self.limiter.ready() {
            return true;
        }
        self.double.pulled = false;
        self.limiter.trigger(settings.cooldown / c.param(4));
        if c.gun().hammer {
            c.set_hammer(false);
        } else {
            c.rotate_cylinder(1);
            self.double.dirty = true;
        }
        if c.gun().chambers[0] != LIVE {
            // FireDry.
            if c.may_dry_fire() {
                c.send(DOUBLE, &[4]);
                c.play_dry();
                c.tell_dry_fired();
            }
            return true;
        }
        let Some(shot) = shot else {
            tracing::error!("NullReferenceException: Object reference not set to an instance of an object");
            return false;
        };
        if !c.may_shoot() {
            return true;
        }
        if c.world.shot_valid(shot) {
            self.fire(c, shot, 1);
        }
        c.others(DOUBLE, &[3]);
        c.tell_shot();
        let clips = &c.def.audio.as_ref().unwrap().shots[0].3;
        c.play_gunshot(clips[(c.param(15) as usize).min(clips.len() - 1)]);
        if c.consumes() {
            c.edit().chambers[0] = DISCHARGED;
        }
        self.record_shots(c, 1);
        self.fire_animation("Fire");
        true
    }

    /// RevolverRouletteModule.ServerTrySpin and its RPC.
    pub(super) fn spin(&mut self, c: &mut Ctx) {
        if self.busy(c, "").is_some() {
            return;
        }
        c.send("RevolverRouletteModule", &[]);
        self.double.spinning = true;
        if c.gun().hammer {
            self.decock(c, Some("Roulette"));
        } else {
            self.anim.trigger("Roulette");
        }
    }
}
