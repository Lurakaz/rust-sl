//! What the modules of a firearm read from the keys of a dummy.
use super::{
    action::{Equipped, Limiter, ADS, INSPECTOR, RELOAD, RELOAD_CLIP, RELOAD_TOGGLE, ROULETTE, TRIGGER},
    canonical, Ctx, World, AUTO, DISRUPTOR, DOUBLE, FLASHLIGHT, MODE, PUMP,
};
use crate::{
    blockers::blocked::{ITEM_PRIMARY_ACTION, ITEM_USAGE},
    dummies::keys::{Key, Keys},
    inventory::dummy::Emulated,
};
use sl_core::Server;
use sl_mirror::NetworkWriter;
use std::collections::VecDeque;

/// AnimatorReloaderModuleBase hold time to unload.
const UNLOAD_HOLD: f32 = 1.;
/// DoubleActionModule: the longest press that cocks the hammer.
const COCK_HOLD: f32 = 0.5;
const SPIN_HOLD: f32 = 1.;
const MODE_COOLDOWN: f64 = 0.4f32 as f64;
/// SimpleInspectorModule.MinimalIdleTime.
const INSPECT_IDLE: f32 = 0.15;

/// The client side state of the modules.
#[derive(Default)]
pub(crate) struct Emulation {
    /// _clientRateLimiter and _clientQueuedShots.
    limiter: Limiter,
    queued: VecDeque<f64>,
    /// _keyHoldTime of the reloader while _isHoldingKey.
    reload: Option<f32>,
    /// _cockingKeyHoldTime.
    cock: f32,
    /// _keyHoldTime of the roulette.
    spin: f32,
    /// DisruptorModeSelector._switchCooldown.
    mode: f64,
    /// SimpleInspectorModule._idleElapsed.
    idle: f32,
}

impl World {
    /// ShotBacktrackData of the current pose.
    fn dummy_shot(&self, srv: &Server, id: u32) -> Vec<u8> {
        let mut w = NetworkWriter::new();
        if let Some(shot) = self.current_shot(srv, id) {
            shot.owner.write_position(&mut w);
            for v in [shot.rotation.i, shot.rotation.j, shot.rotation.k, shot.rotation.w] {
                w.write_f32(v);
            }
            // No primary target.
            w.write_u8(0);
            w.write_u8(0);
        }
        w.as_slice().to_vec()
    }

    pub(in crate::inventory) fn update_dummy_firearm(
        &mut self,
        srv: &mut Server,
        id: u32,
        serial: u16,
        item: &mut Emulated,
        dt: f32,
    ) {
        let Some(mut state) = self.inventory.guns.active.remove(&serial) else {
            return;
        };
        let mut c = self.firearm_ctx(srv, id, serial).unwrap();
        state.emulate(&mut c, &mut item.input.keys, &mut item.gun, dt);
        self.firearm_ticked(srv, id, serial, state);
    }
}

impl Equipped {
    fn emulate(&mut self, c: &mut Ctx, keys: &mut Keys, e: &mut Emulation, dt: f32) {
        let now = c.srv.local_time();
        let def = c.def;
        let mut light = 0;
        for (index, name) in def.modules.iter().enumerate() {
            if !c.held() {
                return;
            }
            let primary = !c.blocked(ITEM_PRIMARY_ACTION);
            let usage = !c.blocked(ITEM_USAGE);
            match canonical(name) {
                // SimpleTriggerModule only syncs the trigger of a local player.
                TRIGGER => {
                    keys.held(Key::Shoot);
                }
                AUTO => {
                    e.limiter.update(dt);
                    let action = def.action.as_ref().unwrap();
                    let cocked = c.gun().flags & super::action::COCKED != 0;
                    if self.trigger_held(c, keys) && cocked && e.limiter.ready() {
                        e.limiter.trigger(1. / c.rate());
                        e.queued.push_back(now + f64::from(action.travel));
                    }
                    if e.queued.front().is_some_and(|&t| t <= now) {
                        e.queued.pop_front();
                        let gun = c.gun();
                        if gun.flags & super::action::COCKED != 0 && gun.flags & super::action::LOCKED == 0 {
                            let mut data = vec![0, gun.stored().clamp(0, 255) as u8, 0];
                            data.extend(c.world.dummy_shot(c.srv, c.id));
                            self.command(c, AUTO, &data);
                        }
                    }
                }
                PUMP => {
                    e.limiter.update(dt);
                    let cocked = c.gun().barrels.is_some_and(|b| b.1 != 0);
                    let ready = e.limiter.ready() && self.pump.idle() && self.limiter.ready() && self.pending.is_empty();
                    if ready && cocked && self.trigger_held(c, keys) {
                        e.limiter.trigger(def.pump.as_ref().unwrap().cooldown / c.param(4));
                        let shot = c.world.dummy_shot(c.srv, c.id);
                        self.command(c, PUMP, &shot);
                    }
                }
                DOUBLE => {
                    if !self.emulate_double(c, keys, e, dt, primary, now) {
                        return;
                    }
                }
                DISRUPTOR => {
                    if self.busy(c, "").is_none() && keys.held(Key::Shoot) && primary {
                        let single = c.gun().single_shot.into();
                        self.command(c, DISRUPTOR, &[6, single]);
                    }
                }
                MODE => {
                    if keys.down(Key::WeaponAlt) && usage && now >= e.mode && self.busy(c, "").is_none() {
                        e.mode = now + MODE_COOLDOWN;
                        let single = !c.gun().single_shot;
                        self.command(c, MODE, &[single.into()]);
                    }
                }
                ADS => {
                    let aim = keys.held(Key::Zoom);
                    self.command(c, ADS, &[aim.into()]);
                }
                module @ (RELOAD | RELOAD_TOGGLE | RELOAD_CLIP) => {
                    let was_holding = e.reload.is_some();
                    let held = keys.held(Key::Reload);
                    if keys.down(Key::Reload) {
                        e.reload = Some(0.);
                    } else if !held {
                        e.reload = None;
                    }
                    if let Some(time) = &mut e.reload {
                        *time += dt;
                        if *time >= UNLOAD_HOLD {
                            e.reload = None;
                            self.command(c, module, &[1]);
                        }
                    } else if was_holding {
                        self.command(c, module, &[0]);
                    }
                    let interrupts = module == RELOAD_TOGGLE && (self.reloading || self.unloading);
                    if interrupts && (keys.down(Key::Shoot) | keys.down(Key::Zoom)) {
                        self.command(c, module, &[2]);
                    }
                }
                ROULETTE => {
                    if !primary {
                        continue;
                    }
                    if !keys.held(Key::WeaponAlt) || self.busy(c, "").is_some() {
                        e.spin = 0.;
                        continue;
                    }
                    e.spin += dt;
                    if e.spin > SPIN_HOLD {
                        self.command(c, ROULETTE, &[]);
                    }
                }
                INSPECTOR => {
                    e.idle = if self.can_inspect(c) { e.idle + dt } else { 0. };
                    if !self.inspecting && e.idle >= INSPECT_IDLE && keys.down(Key::InspectItem) && usage {
                        self.command(c, INSPECTOR, &[]);
                    }
                }
                FLASHLIGHT => {
                    let attachment = def.attachments_of(FLASHLIGHT).nth(light).map(|a| a.0);
                    light += 1;
                    let enabled = attachment.is_some_and(|a| c.gun().code & (1 << a) != 0);
                    if enabled && keys.down(Key::ToggleFlashlight) {
                        c.toggle_light(index as u8);
                    }
                }
                _ => {}
            }
        }
    }

    /// ITriggerControllerModule.TriggerHeld. The action modules are in
    /// IgnoredBusyModules.
    fn trigger_held(&self, c: &Ctx, keys: &Keys) -> bool {
        let mut modules = c.def.modules.iter().map(|m| canonical(m));
        keys.is_held(Key::Shoot)
            && !c.blocked(ITEM_PRIMARY_ACTION)
            && !modules.any(|m| !matches!(m, AUTO | PUMP | DOUBLE) && self.module_busy(c, m))
    }

    /// DoubleActionModule.EquipUpdate. Fire only resets the trigger pull of the
    /// local player, so a dummy keeps firing after its first pull until it
    /// holsters the revolver, and a live round throws: false, which ends the
    /// update of the item.
    fn emulate_double(&mut self, c: &mut Ctx, keys: &mut Keys, e: &mut Emulation, dt: f32, primary: bool, now: f64) -> bool {
        let settings = c.def.double.as_ref().unwrap();
        let cocking = keys.held(Key::WeaponAlt);
        if self.busy(c, "").is_none() && primary {
            if cocking {
                e.cock += dt;
            } else {
                let held = std::mem::take(&mut e.cock);
                if held > 0. && held < COCK_HOLD {
                    self.command(c, DOUBLE, &[8]);
                }
            }
            if self.trigger_held(c, keys) {
                // DoubleActionTime.
                self.double.pull = Some(now + f64::from(settings.time / c.param(23)));
                if !c.gun().hammer {
                    self.command(c, DOUBLE, &[7]);
                }
            }
        }
        if self.double.pull.is_some_and(|end| now >= end || c.gun().hammer) {
            return self.double_fire(c, settings, None);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{definition, AUTOSYNC};
    use super::*;
    use crate::{inventory::ItemType, roles::RoleTypeId as Role, test_support::Lobby};
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn a_dummy_revolver_throws_on_live_rounds_and_keeps_firing() {
        let kind = ItemType::GunRevolver;
        let mut l = Lobby::new(1, Default::default()).await;
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, Role::ClassD);
        l.world.update_dummies(&mut l.server, 0.02);
        let serial = l.world.server_add_item(&mut l.server, n, kind).unwrap();
        l.world.request_dummy_action(&mut l.server, n, "GunRevolver_(ANY)", "Equip");
        l.world.inventory.guns.by_serial.get_mut(&serial).unwrap().chambers = [2, 1, 1, 0, 0, 0, 0, 0];
        let index = definition(kind).unwrap().index(DOUBLE).unwrap();
        let (mut headers, mut pulled) = (Vec::new(), false);
        let mut seen = vec![l.world.inventory.guns.by_serial[&serial].chambers];
        let end = Instant::now() + Duration::from_secs(10);
        while seen.len() < 5 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
            l.server.begin_frame();
            l.world.update_firearms(&mut l.server, &[n], 0.02);
            l.world.update_dummies(&mut l.server, 0.02);
            pulled = pulled || l.world.request_dummy_action(&mut l.server, n, "GunRevolver_(ANY)", "Shoot->Hold") != 0;
            let chambers = l.world.inventory.guns.by_serial[&serial].chambers;
            if seen.last() != Some(&chambers) {
                l.world.request_dummy_action(&mut l.server, n, "GunRevolver_(ANY)", "Shoot->Release");
                seen.push(chambers);
            }
            let viewer = l.players[0];
            let sent = l.outgoing(viewer, AUTOSYNC);
            headers.extend(sent.iter().filter(|m| m[4] == kind as u8 && m[6] == index && m[2..4] != [0, 0]).map(|m| m[7]));
        }
        // One pull turns the cylinder over and over; the live rounds stay.
        assert_eq!(
            seen[1..],
            [[1, 1, 0, 0, 0, 2, 0, 0], [1, 0, 0, 0, 2, 1, 0, 0], [0, 0, 0, 2, 1, 1, 0, 0], [0, 0, 2, 1, 1, 0, 0, 0]]
        );
        headers.retain(|h| (3..=7).contains(h));
        // StartPulling once, no RpcFire, then an RpcDryFire per empty chamber.
        assert_eq!(headers, [7, 4, 4]);
        // Only holstering resets the pull.
        l.world.request_dummy_action(&mut l.server, n, "GunRevolver_(ANY)", "Holster");
        l.world.update_dummies(&mut l.server, 0.02);
        assert!(l.world.inventory.guns.active.get(&serial).is_none_or(|a| a.double.pull.is_none()));
    }
}
