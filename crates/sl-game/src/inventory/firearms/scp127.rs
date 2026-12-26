//! SCP-127: Scp127TierManagerModule, Scp127MagazineModule, Scp127HumeModule
//! and the tiers of its action and hitreg modules.
use crate::HashMap;
use super::{autosync, Ctx, Gun, ItemType, World, TIERS};
use crate::{
    damage::{DamageHandler, Kind},
    roles::RoleTypeId as Role,
    stats::StatId,
};
use serde::Deserialize;
use sl_core::Server;
use sl_plugin::api::{Item, Player};

/// DeathTranslations.Scp127Bullets.
pub(super) const TRANSLATION: u8 = 30;
/// LowRewardRoleOnDamageExpMultiplier and DamageToHumeExpMultiplier.
const ZOMBIE_EXP: f32 = 0.5;
const HUME_EXP: f32 = 0.5;

#[derive(Deserialize)]
pub(super) struct Settings {
    /// Scp127ActionModule._fireRates.
    rates: Vec<(u8, f32)>,
    /// Scp127Hitscan._statPairs: damage, penetration and bullet inaccuracy.
    stats: Vec<(u8, f32, f32, f32)>,
    /// Scp127HumeModule by tier.
    shield: Vec<f32>,
    shield_regen: f32,
    shield_decay: f32,
    damage_pause: f32,
    unequip_delay: f32,
    /// Scp127MagazineModule by tier: bullets per second and post fire delay.
    regeneration: Vec<(f32, f32)>,
    kill_ammo: i32,
    rank_ammo: i32,
    /// Scp127TierManagerModule.
    kill: f32,
    passive: f32,
    pub interval: f32,
    /// Experience of the second and later tiers.
    thresholds: Vec<f32>,
}
impl Settings {
    /// GetTierForExp.
    fn tier(&self, exp: f32) -> u8 {
        self.thresholds.iter().filter(|&&t| t <= exp).count() as u8
    }
    /// GetExpForTier.
    fn exp(&self, tier: usize) -> f32 {
        tier.checked_sub(1).and_then(|i| self.thresholds.get(i)).copied().unwrap_or(0.)
    }
    /// GetProgress as CompressedProgress.
    fn progress(&self, tier: u8, exp: f32) -> u8 {
        let (from, to) = (self.exp(tier.into()), self.exp(usize::from(tier) + 1));
        if to == 0. {
            return 0;
        }
        (((exp - from) / (to - from)).clamp(0., 1.) * 255.) as u8
    }
}
fn settings() -> &'static Settings {
    super::definition(ItemType::GunSCP127).unwrap().scp127.as_ref().unwrap()
}

/// Scp127TierManagerModule.OwnerStats.
#[derive(Clone, Copy, Default)]
struct Stats {
    tier: u8,
    progress: u8,
    exp: f32,
}

/// Scp127HumeModule.HumeShieldSession.
struct Session {
    hub: u32,
    item: u16,
    last_damage: f64,
    unequip: f64,
    /// HsRegeneration of the equipped module.
    regen: f32,
}

#[derive(Default)]
pub(super) struct Scp127 {
    /// ProgressDatabase by serial and owner.
    stats: HashMap<(u16, u32), Stats>,
    sessions: Vec<Session>,
    /// Scp127MagazineModule.DropTimes.
    dropped: HashMap<u16, f64>,
}

#[cfg(test)]
impl Scp127 {
    pub fn forget_damage(&mut self) {
        self.sessions.iter_mut().for_each(|s| s.last_damage = f64::NEG_INFINITY);
    }
}

impl Ctx<'_> {
    fn tier(&self) -> usize {
        self.world.scp127_tier(self.serial, self.id).into()
    }
    /// Scp127ActionModule.BaseFireRate.
    pub(super) fn scp127_rate(&self) -> Option<f32> {
        let rates = &self.def.scp127.as_ref()?.rates;
        rates.iter().find(|r| usize::from(r.0) == self.tier()).map(|r| r.1)
    }
    pub(super) fn scp127_stats(&self) -> Option<[f32; 3]> {
        let stats = &self.def.scp127.as_ref()?.stats;
        stats.iter().find(|s| usize::from(s.0) == self.tier()).map(|s| [s.1, s.2, s.3])
    }
    pub(super) fn send_tier(&mut self) {
        self.world.send_tier(self.srv, self.serial, self.id);
    }

    /// Scp127MagazineModule.ServerOnFired.
    pub(super) fn scp127_fired(&mut self) {
        if let Some(settings) = &self.def.scp127 {
            self.instance().pause = settings.regeneration[self.tier()].1;
            self.voice_fired();
        }
    }
    /// Scp127MagazineModule.ServerGrantRewardSafe.
    fn grant(&mut self, reward: i32) {
        let amount = reward.min(self.capacity() - self.gun().stored());
        if amount != 0 {
            self.modify_mag(amount);
        }
    }
    /// Scp127MagazineModule.OnAdded: the bullets regenerated on the ground.
    pub(super) fn regenerate_dropped(&mut self) {
        let Some(&since) = self.world.inventory.guns.scp127.dropped.get(&self.serial) else {
            return;
        };
        let elapsed = (self.srv.local_time() - since) as f32;
        if elapsed < 0. {
            self.instance().pause = -elapsed;
        } else {
            self.grant((elapsed * settings().regeneration[self.tier()].0) as i32);
        }
    }

    /// Scp127TierManagerModule.EquipUpdate; returns the remaining interval.
    pub(super) fn passive_exp(&mut self, remaining: f32, dt: f32) -> f32 {
        let settings = settings();
        let mut remaining = remaining - settings.interval * dt;
        if remaining <= 0. {
            self.world.scp127_exp(self.srv, self.id, self.serial, settings.passive);
            remaining += settings.interval;
        }
        remaining
    }

    /// Scp127HumeModule.OnEquipped.
    pub(super) fn scp127_equipped(&mut self) {
        let (hub, item) = (self.id, self.serial);
        let human = self.world.current_role(hub).is_some_and(|r| r.role.is_human());
        let sessions = &mut self.world.inventory.guns.scp127.sessions;
        if human && !sessions.iter().any(|s| s.hub == hub) {
            sessions.push(Session { hub, item, last_damage: 0., unequip: 0., regen: 0. });
        }
    }
    /// Scp127HumeModule.OnHolstered.
    pub(super) fn scp127_holstered(&mut self) {
        let unequip = self.srv.local_time() + f64::from(settings().unequip_delay);
        let sessions = &mut self.world.inventory.guns.scp127.sessions;
        for s in sessions.iter_mut().filter(|s| s.hub == self.id) {
            s.regen = 0.;
            s.unequip = unequip;
        }
    }
}

impl World {
    /// Scp127TierManagerModule.GetTierForItem.
    fn scp127_tier(&self, serial: u16, owner: u32) -> u8 {
        self.inventory.guns.scp127.stats.get(&(serial, owner)).map_or(0, |s| s.tier)
    }
    /// Scp127TierManagerModule.ServerSendStats.
    fn send_tier(&self, srv: &mut Server, serial: u16, owner: u32) {
        let stats = self.inventory.guns.scp127.stats.get(&(serial, owner)).copied().unwrap_or_default();
        let mut data = [0; 8];
        data[..2].copy_from_slice(&serial.to_le_bytes());
        data[2..6].copy_from_slice(&owner.to_le_bytes());
        data[6..].copy_from_slice(&[stats.tier, stats.progress]);
        let kind = ItemType::GunSCP127;
        let index = super::definition(kind).and_then(|d| d.index(TIERS)).unwrap();
        self.send_to_ready(srv, autosync(serial, kind, index, &data).as_slice());
    }
    /// Scp127TierManagerModule.ServerOnPlayerConnected.
    pub(super) fn send_tiers(&self, srv: &mut Server) {
        for (&serial, instance) in &self.inventory.guns.instances {
            if self.inventory.guns.by_serial[&serial].kind == ItemType::GunSCP127 {
                self.send_tier(srv, serial, instance.owner);
            }
        }
    }

    /// Scp127TierManagerModule.ServerIncreaseExp.
    pub(super) fn scp127_exp(&mut self, srv: &mut Server, owner: u32, serial: u16, amount: f32) {
        let settings = settings();
        let (player, item) = (Player(owner), Item(serial.into()));
        let Some(asked) = ask!(self, srv, Scp127GainingExperience { player, item, amount }) else {
            return;
        };
        let amount = crate::plugins::finite(asked.amount);
        let old = self.inventory.guns.scp127.stats.get(&(serial, owner)).copied().unwrap_or_default();
        let mut tier = settings.tier(old.exp + amount);
        if tier != old.tier && !allowed!(self, srv, Scp127LevelingUp { player, item, tier: u32::from(tier) + 1 }) {
            tier = old.tier;
        }
        let stats = self.inventory.guns.scp127.stats.entry((serial, owner)).or_default();
        stats.exp += amount;
        stats.tier = tier;
        stats.progress = settings.progress(stats.tier, stats.exp);
        let leveled = stats.tier != old.tier;
        if leveled || stats.progress != old.progress {
            self.send_tier(srv, serial, owner);
        }
        tell!(self, srv, Scp127GainedExperience { player, item, amount });
        if leveled {
            // ToothAndNailHandler.
            if self.inventory.guns.scp127.stats[&(serial, owner)].tier >= 2 {
                self.achieve(srv, owner, crate::achievements::Name::ToothAndNail);
            }
            if let Some(mut c) = self.firearm_ctx(srv, owner, serial) {
                c.voice_rankup();
                c.grant(settings.rank_ammo);
            }
            tell!(self, srv, Scp127LeveledUp { player, item, tier: u32::from(tier) + 1 });
        }
    }

    /// Scp127TierManagerModule.VerifyDamage: the owner and serial of the firearm.
    fn scp127_attacker(&self, h: &DamageHandler) -> Option<(u32, u16)> {
        if !matches!(h.kind, Kind::CustomReasonFirearm { translation: TRANSLATION, .. }) || h.friendly_fire {
            return None;
        }
        let owner = h.attacker.hub?;
        let serial = self.held_serial(owner);
        let kind = self.inventory(owner)?.items.get(serial)?.kind;
        (kind == ItemType::GunSCP127).then_some((owner, serial))
    }
    /// OnAnyPlayerDamaged of Scp127TierManagerModule and Scp127HumeModule.
    pub(crate) fn scp127_damaged(&mut self, srv: &mut Server, id: u32, h: &DamageHandler) {
        let now = srv.local_time();
        for s in self.inventory.guns.scp127.sessions.iter_mut().filter(|s| s.hub == id) {
            s.last_damage = now;
        }
        if let Some((owner, serial)) = self.scp127_attacker(h) {
            let mut amount = h.dealt_health + h.absorbed_ahp + h.absorbed_hume;
            if self.stats(id).is_some_and(|s| s.cur(StatId::HumeShield) > 0.) {
                amount *= HUME_EXP;
            }
            if self.current_role(id).is_some_and(|r| r.role == Role::Scp0492) {
                amount *= ZOMBIE_EXP;
            }
            self.scp127_exp(srv, owner, serial, amount);
            self.voice_damaged(serial);
        }
    }
    /// Scp127TierManagerModule.OnAnyPlayerDied.
    pub(crate) fn scp127_player_died(&mut self, srv: &mut Server, id: u32, h: &DamageHandler) {
        let settings = settings();
        let role = self.current_role(id).map_or(Role::None, |r| r.role);
        if let Some((owner, serial)) = self.scp127_attacker(h) {
            if role != Role::Scp0492 {
                self.scp127_exp(srv, owner, serial, settings.kill);
                if let Some(mut c) = self.firearm_ctx(srv, owner, serial) {
                    c.grant(settings.kill_ammo);
                    c.voice_kill(role);
                }
            }
        }
        for serial in self.scp127_forget(id) {
            self.send_tier(srv, serial, id);
        }
        self.voice_player_died(srv, id);
    }
    fn scp127_forget(&mut self, id: u32) -> Vec<u16> {
        let stats = &mut self.inventory.guns.scp127.stats;
        let serials: Vec<u16> = stats.keys().filter(|k| k.1 == id).map(|k| k.0).collect();
        stats.retain(|k, _| k.1 != id);
        serials
    }
    /// OnServerRoleSet of Scp127HumeModule.
    pub(crate) fn scp127_role_set(&mut self, id: u32) {
        self.inventory.guns.scp127.sessions.retain(|s| s.hub != id);
    }
    /// OnPlayerRemoved.
    pub(crate) fn scp127_left(&mut self, id: u32) {
        self.scp127_role_set(id);
        self.scp127_forget(id);
        self.inventory.guns.instances.retain(|_, i| i.owner != id);
    }
    /// Scp127MagazineModule.OnRemoved with a pickup.
    pub(in crate::inventory) fn scp127_dropped(&mut self, srv: &mut Server, id: u32, serial: u16) {
        self.voice_dropped(srv, id, serial);
        let guns = &mut self.inventory.guns;
        let pause = guns.instances.get(&serial).map_or(0., |i| i.pause.max(0.));
        guns.scp127.dropped.insert(serial, srv.local_time() + f64::from(pause));
    }

    /// Scp127HumeModule.HsMax and HsRegeneration of every carried SCP-127.
    pub(crate) fn scp127_hume(&self, id: u32) -> (f32, f32) {
        let guns = &self.inventory.guns;
        if guns.scp127.sessions.is_empty() && guns.scp127.stats.is_empty() {
            return (0., 0.);
        }
        let mut max = 0.;
        for (&serial, _) in guns.instances.iter().filter(|(_, i)| i.owner == id) {
            if guns.by_serial[&serial].kind == ItemType::GunSCP127 {
                max += self.scp127_shield(serial, id);
            }
        }
        (max, guns.scp127.sessions.iter().find(|s| s.hub == id).map_or(0., |s| s.regen))
    }
    fn scp127_shield(&self, serial: u16, id: u32) -> f32 {
        let ahp = self.stats(id).map_or(0., |s| s.cur(StatId::Ahp));
        (settings().shield[usize::from(self.scp127_tier(serial, id))] - ahp).max(0.)
    }

    /// Scp127MagazineModule.AlwaysUpdate and Scp127HumeModule.ServerUpdateSessions.
    pub(super) fn update_scp127(&mut self, srv: &mut Server, dt: f32) {
        let settings = settings();
        let guns = &self.inventory.guns;
        let is_127 = |g: &Gun| g.kind == ItemType::GunSCP127;
        let carried: Vec<(u16, u32)> = guns
            .instances
            .iter()
            .filter(|(s, _)| guns.by_serial.get(s).is_some_and(is_127))
            .map(|(&s, i)| (s, i.owner))
            .collect();
        for (serial, owner) in carried {
            let speed = settings.regeneration[usize::from(self.scp127_tier(serial, owner))].0;
            let mut c = self.firearm_ctx(srv, owner, serial).unwrap();
            c.update_voice();
            let instance = c.instance();
            if instance.pause > 0. {
                instance.pause -= dt;
                continue;
            }
            instance.progress += dt * speed;
            let bullets = instance.progress.floor();
            instance.progress -= bullets;
            for _ in 0..bullets as u32 {
                c.grant(1);
            }
        }
        let now = srv.local_time();
        for i in (0..self.inventory.guns.scp127.sessions.len()).rev() {
            let Session { hub, item, last_damage, unequip, .. } = self.inventory.guns.scp127.sessions[i];
            let held = self.held_serial(hub);
            let carried = |serial: u16| {
                let item = self.inventory(hub).and_then(|inv| inv.items.get(serial));
                item.is_some_and(|i| i.kind == ItemType::GunSCP127)
            };
            // EquippedModule sticks to the first instance until it is destroyed.
            let equipped = if carried(item) { item == held } else { carried(held) };
            let current = self.stats(hub).map_or(0., |s| s.cur(StatId::HumeShield));
            if equipped {
                let max = self.scp127_shield(held, hub);
                let paused = now - last_damage <= f64::from(settings.damage_pause);
                let session = &mut self.inventory.guns.scp127.sessions[i];
                session.item = held;
                session.regen = if current > max || paused { 0. } else { settings.shield_regen };
                if current > max {
                    self.set_hume(srv, hub, max);
                }
            } else if unequip <= now {
                let value = (current - dt * settings.shield_decay).max(0.);
                self.set_hume(srv, hub, value);
                if value <= 0. {
                    self.inventory.guns.scp127.sessions.remove(i);
                }
            }
        }
    }
}
