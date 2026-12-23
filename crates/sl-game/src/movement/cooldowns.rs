//! Christmas.Scp2536.Gifts.AbilityCooldownReset: the SCP cooldowns it clears.
use super::{scp049, scp173, scp939, Role};
use crate::{subroutines::Recipients::Ready, World};
use sl_core::Server;

/// Scp096ChargeAbility in the SCP-096 subroutine order.
const CHARGE: u8 = 5;

impl World {
    /// CanBeGranted: whether any of the role's abilities is on cooldown.
    pub(crate) fn ability_cooldowns(&self, id: u32, now: f64) -> bool {
        let m = &self.movement;
        match self.current_role(id).map(|r| r.role) {
            Some(Role::Scp173) => {
                m.statues.get(&id).is_some_and(|s| !s.breakneck_cd.is_ready(now) || !s.tantrum_cd.is_ready(now))
            }
            Some(Role::Scp939) => m.dogs.get(&id).is_some_and(|d| !d.cloud_cd.is_ready(now)),
            Some(Role::Scp049) => {
                m.doctors.get(&id).is_some_and(|d| !d.sense.is_ready(now) || !d.call.is_ready(now))
            }
            Some(Role::Scp096) => m.motors.get(&id).is_some_and(|m| !m.rage.cooldown.is_ready(now)),
            _ => false,
        }
    }
    /// ServerGrant: clears and resends them.
    pub(crate) fn clear_ability_cooldowns(&mut self, srv: &mut Server, id: u32) {
        let role = self.current_role(id).map(|r| r.role);
        let m = &mut self.movement;
        match role {
            Some(Role::Scp173) => {
                if let Some(s) = m.statues.get_mut(&id) {
                    s.breakneck_cd.clear();
                    s.tantrum_cd.clear();
                }
                self.sync_173(srv, id, scp173::BREAKNECK, Ready);
                self.sync_173(srv, id, scp173::TANTRUM, Ready);
            }
            Some(Role::Scp939) => {
                if let Some(d) = m.dogs.get_mut(&id) {
                    d.cloud_cd.clear();
                }
                self.disclose_939(srv, id, scp939::CLOUD, Ready);
            }
            Some(Role::Scp049) => {
                if let Some(d) = m.doctors.get_mut(&id) {
                    d.sense.clear();
                    d.call.clear();
                }
                self.sync_doctor(srv, id, scp049::SENSE, Ready);
                self.sync_doctor(srv, id, scp049::CALL, Ready);
            }
            Some(Role::Scp096) => {
                if let Some(m) = m.motors.get_mut(&id) {
                    m.rage.cooldown.clear();
                }
                self.sync_096(srv, id, CHARGE);
            }
            _ => {}
        }
    }
    #[cfg(test)]
    pub(crate) fn start_ability_cooldowns(&mut self, id: u32, now: f64) {
        let m = &mut self.movement;
        m.statues.entry(id).and_modify(|s| s.tantrum_cd.trigger(now, 9.));
        m.dogs.entry(id).and_modify(|d| d.cloud_cd.trigger(now, 9.));
        m.doctors.entry(id).and_modify(|d| d.sense.trigger(now, 9.));
        m.motors.entry(id).and_modify(|m| m.rage.cooldown.trigger(now, 9.));
    }
}
