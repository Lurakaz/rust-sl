//! ParticleDisruptor: DisruptorActionModule, DisruptorHitregModule and
//! DisruptorWorldmodelActionExtension of the dropped weapon.
use super::{
    action::{Equipped, NO_DUCKING},
    autosync, definition, Ctx, ItemType, World, DISRUPTOR,
};
use crate::{
    damage::Footprint,
    movement::ballistics::{Beam, Bullet, Shot},
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::NetworkReader;
use std::collections::VecDeque;

/// DisruptorActionModule.FiringState.
const RAPID: u8 = 1;
const SINGLE: u8 = 2;
const TICKET_TIMEOUT: f32 = 0.07;
/// DisruptorWorldmodelActionExtension prefab values.
const SINGLE_FORCE: f32 = 90.;
const RAPID_FORCE: f32 = 30.;
const TORQUE: f32 = 4.;
const BREAKING_SPEED: f32 = 2.;
const BREAKING_THRESHOLD: f32 = 1.3;
/// Physics.defaultMaxAngularSpeed.
const MAX_ANGULAR: f32 = 7.;

fn shot_times(mode: u8) -> &'static [f32] {
    match mode {
        SINGLE => &[2.5],
        RAPID => &[1., 1.25, 1.5],
        _ => &[],
    }
}

#[derive(Default)]
pub(super) struct Action {
    /// _curFiringState, _lastActiveFiringState and _firingElapsed.
    mode: u8,
    last: u8,
    elapsed: f32,
    clock: f32,
    /// _receivedShots, which never expire, and _shotTickets.
    shots: VecDeque<Shot>,
    tickets: VecDeque<f32>,
    /// _alreadyDroppedBattery.
    pub dropped_battery: bool,
}
impl Action {
    pub fn firing(&self) -> bool {
        self.mode != 0
    }
    pub fn stop(&mut self) {
        self.mode = 0;
        self.elapsed = 0.;
    }
}

/// A dropped disruptor with scheduled shots, or one that dissolves.
pub(super) struct Dropped {
    net: u32,
    serial: u16,
    attacker: Footprint,
    mode: u8,
    shots: Vec<f32>,
    /// _breakingProgress once ServerSendBrokenRpc ran.
    breaking: Option<f32>,
}

#[cfg(test)]
impl Dropped {
    pub fn net_id(&self) -> u32 {
        self.net
    }
}

/// DisruptorHitregModule.BasePenetration.
pub(super) const PENETRATION: f32 = 1.;
fn beam_bullet(mode: u8, penetrations: i32, running: f32, inaccuracy: f32) -> Bullet<'static> {
    let (damage, falloff) = if mode == SINGLE { (800., 75.) } else { (250., 30.) };
    Bullet {
        beam: Some(Beam { state: mode, penetrations }),
        buckshot: None,
        impact: None,
        reason: None,
        weapon: ItemType::ParticleDisruptor as i8,
        ammo: -1,
        damage,
        penetration: PENETRATION,
        full: 25.,
        falloff,
        inaccuracy,
        running,
        count: 1,
        barrels: &[],
    }
}

impl Ctx<'_> {
    /// ParticleDisruptor.ServerDestroyItem.
    pub(super) fn destroy_disruptor(&mut self) {
        self.world.send_broken(self.srv, self.serial);
        self.world.server_remove_item(self.srv, self.id, self.serial);
    }
}

impl Equipped {
    /// DisruptorActionModule.ServerProcessCmd.
    pub(super) fn disruptor_command(&mut self, c: &mut Ctx, data: &[u8]) {
        match data {
            [6, single] => {
                let gun = c.gun();
                if gun.reload_required || self.disruptor.firing() || gun.stored() == 0 {
                    return;
                }
                if !c.may_shoot() {
                    c.send(DISRUPTOR, &[4]);
                    return;
                }
                let (single, last) = (*single != 0, gun.stored() == 1);
                c.send(DISRUPTOR, &[3, single.into(), last.into()]);
                // StartFiring.
                self.disruptor.mode = if single { SINGLE } else { RAPID };
                self.disruptor.last = self.disruptor.mode;
                self.anim.trigger(match (single, last) {
                    (true, false) => "FireSingle",
                    (true, true) => "FireSingleLast",
                    (false, false) => "FireRapid",
                    (false, true) => "FireRapidLast",
                });
                // FiringModeAudio.Play: the action clip has a fixed range.
                let clips = &c.def.audio.as_ref().and_then(|a| a.disruptor).unwrap()[if single { 0 } else { 4 }..];
                c.play_gunshot(clips[2 + usize::from(last)]);
                c.play(clips[usize::from(last)], NO_DUCKING, 15., 1.);
                c.modify_mag(-1);
                c.tell_shot();
            }
            [7, shot @ ..] => {
                if let Some(shot) = c.world.read_shot(c.srv, c.id, &mut NetworkReader::new(shot)) {
                    self.disruptor.shots.push_back(shot);
                    self.shot_requests(c);
                }
            }
            _ => {}
        }
    }

    /// DisruptorActionModule.EquipUpdate.
    pub(super) fn update_disruptor(&mut self, c: &mut Ctx, dt: f32) {
        let action = &mut self.disruptor;
        action.clock += dt;
        if action.firing() {
            let (start, end) = (action.elapsed, action.elapsed + dt);
            action.elapsed = end;
            for &time in shot_times(action.mode) {
                if time > start && time <= end {
                    // TriggerFire.
                    self.disruptor.tickets.push_back(self.disruptor.clock);
                    self.shot_requests(c);
                }
            }
        }
        if c.held() {
            self.shot_requests(c);
        }
    }

    /// DisruptorActionModule.ServerUpdateShotRequests.
    fn shot_requests(&mut self, c: &mut Ctx) {
        let action = &mut self.disruptor;
        let Some(&ticket) = action.tickets.front() else {
            return;
        };
        let shot = match action.shots.pop_front() {
            Some(shot) => Some(shot),
            None if action.clock - ticket < TICKET_TIMEOUT => return,
            None => c.world.current_shot(c.srv, c.id),
        };
        action.tickets.pop_front();
        let mode = action.last;
        if let Some(shot) = shot.filter(|s| c.world.shot_valid(s)) {
            // The division also applies to rapid shots, with the count that
            // the last single shot of this item left behind.
            let penetrations = c.instance().penetrations;
            let bullet = Bullet {
                impact: c.impact(),
                ..beam_bullet(mode, penetrations, c.running(), c.inaccuracy(self))
            };
            if let Some(count) = c.world.hitscan(c.srv, c.id, &shot, bullet) {
                c.instance().penetrations = count;
            }
        }
        c.others(DISRUPTOR, &[5, mode]);
    }
}

impl World {
    /// ParticleDisruptor.ServerSendBrokenRpc: a main RPC of the item.
    fn send_broken(&mut self, srv: &mut Server, serial: u16) {
        let m = autosync(serial, ItemType::ParticleDisruptor, u8::MAX, &serial.to_le_bytes());
        self.send_to_ready(srv, m.as_slice());
    }

    /// ParticleDisruptor.AllowHolster.
    pub(crate) fn disruptor_allow_holster(&self, serial: u16) -> bool {
        self.inventory.guns.active.get(&serial).is_none_or(|s| !s.disruptor.firing())
    }
    /// ParticleDisruptor.ServerDropItem: an empty one is destroyed.
    pub(in crate::inventory) fn disruptor_drop(&mut self, srv: &mut Server, id: u32, serial: u16) -> Option<Option<u32>> {
        if !self.disruptor_allow_holster(serial) {
            return None;
        }
        let mut c = self.firearm_ctx(srv, id, serial)?;
        (c.gun().stored() == 0).then(|| {
            c.destroy_disruptor();
            None
        })
    }
    /// DisruptorActionModule.OnRemoved: the pickup finishes the shots.
    pub(in crate::inventory) fn disruptor_dropped(&mut self, srv: &mut Server, id: u32, serial: u16, net: u32) {
        let attacker = self.footprint(id);
        let Some(action) = self.inventory.guns.active.get(&serial).map(|s| &s.disruptor).filter(|a| a.firing()) else {
            return;
        };
        let shots = shot_times(action.mode).iter().map(|t| t - action.elapsed).collect();
        let dropped = Dropped { net, serial, attacker, mode: action.mode, shots, breaking: None };
        self.inventory.guns.disruptors.push(dropped);
        if let Some(mut c) = self.firearm_ctx(srv, id, serial) {
            c.edit().reload_required = true;
            c.send(DISRUPTOR, &[0]);
        }
    }
    /// DisruptorWorldmodelActionExtension.LockPrefab.
    pub(in crate::inventory) fn disruptor_locked(&self, net: u32) -> bool {
        self.inventory.guns.disruptors.iter().any(|d| d.net == net)
    }

    /// DisruptorWorldmodelActionExtension.Update.
    pub(super) fn update_dropped_disruptors(&mut self, srv: &mut Server, dt: f32) {
        let mut dropped = std::mem::take(&mut self.inventory.guns.disruptors);
        dropped.retain_mut(|d| {
            if !self.inventory.pickups.bodies.contains_key(&d.net) {
                return false;
            }
            if let Some(progress) = &mut d.breaking {
                *progress += dt * BREAKING_SPEED;
                if *progress > BREAKING_THRESHOLD {
                    self.destroy_pickup(srv, d.net);
                    return false;
                }
                return true;
            }
            for i in 0..d.shots.len() {
                if d.shots[i] >= 0. {
                    d.shots[i] -= dt;
                    if d.shots[i] <= 0. {
                        d.shots[i] = -1.;
                        self.dropped_disruptor_fire(srv, d);
                    }
                }
            }
            if d.shots.iter().any(|&t| t > 0.) {
                return true;
            }
            let empty = self.inventory.guns.by_serial.get(&d.serial).is_none_or(|g| g.stored() == 0);
            if empty {
                self.send_broken(srv, d.serial);
                d.breaking = Some(0.);
            }
            empty
        });
        self.inventory.guns.disruptors.append(&mut dropped);
    }

    /// DisruptorWorldmodelActionExtension.ServerFire with
    /// DisruptorHitregModule.TemplateSimulateShot.
    fn dropped_disruptor_fire(&mut self, srv: &mut Server, d: &Dropped) {
        let kind = ItemType::ParticleDisruptor;
        let def = definition(kind).unwrap();
        let (Some([tip, direction]), Some(body)) = (def.barrel, self.inventory.pickups.bodies.get(&d.net)) else {
            return;
        };
        let (position, rotation) = (body.position, body.rotation);
        let tip = rotation * Vector::from(tip);
        let direction = (rotation * Vector::from(direction)).normalize();
        let gun = self.inventory.guns.by_serial.get(&d.serial).copied();
        let bullet = Bullet { impact: gun.and_then(|g| super::extras::impact(&g)), ..beam_bullet(d.mode, 0, 0., 0.) };
        let beam = bullet.beam.unwrap();
        self.simulate_disruptor(srv, d.attacker.clone(), (position + tip, direction), beam, &bullet);
        let [lo, hi] = d.serial.to_le_bytes();
        if let Some(index) = def.index("DisruptorHitregModule") {
            self.send_to_ready(srv, autosync(0, kind, index, &[lo, hi, d.mode]).as_slice());
        }
        // The force applies at the barrel tip and the relative torque about the
        // local X axis. A rod of the weapon's reach stands in for the inertia
        // tensor; the angular velocity always hits its limit.
        let force = if d.mode == SINGLE { SINGLE_FORCE } else { RAPID_FORCE };
        if let Some(body) = self.inventory.pickups.bodies.get_mut(&d.net) {
            body.sleeping = false;
            body.velocity -= direction * (force / def.weight);
            let torque = tip.cross(&(-direction * force)) + rotation * Vector::x() * (TORQUE * force);
            body.angular += torque * (3. / (def.weight * tip.norm_squared()));
            let speed = body.angular.norm();
            if speed > MAX_ANGULAR {
                body.angular *= MAX_ANGULAR / speed;
            }
        }
    }
}
