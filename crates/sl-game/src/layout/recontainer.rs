//! PlayerRoles.PlayableScps.Scp079.Scp079Recontainer (server side).
//!
//! Serialized fields are identical in the three sharedassets2 variants of the
//! HCZ_079 room (398218, 407135, 412099).
use super::{
    doors::{lock, Kind},
    World,
};
use crate::{
    cassie::{subtitle, Announcement, Part, Payload, Variant},
    damage::{translations::RECONTAINED, DamageHandler},
    roles::{RoleTypeId as Role, Team},
};
use sl_core::Server;
use sl_plugin::api::Player;

pub(crate) const LOCKDOWN_DURATION: f32 = 10.;
pub(crate) const PROGRESS: &str = "$spacing_0.8 {0} $spacing_0.8 outof $spacing_0.8 {1} generators activated";
pub(crate) const ALL_ACTIVATED: &str = " . allgeneratorsengaged";
pub(crate) const COUNTDOWN: &str = "$spacing_0.8 overcharge $spacing_0.8 in $spacing_1 3 $spacing_1 2 1";
pub(crate) const FAILURE: &str = "facility is back in operational mode";

#[derive(Default)]
pub(crate) struct Recontainer {
    already_recontained: bool,
    success: bool,
    prev_engaged: usize,
    pub(crate) containment_unlocked: bool,
    /// `_unlockStopwatch` while running.
    unlock_elapsed: Option<f32>,
    locked_doors: Vec<usize>,
    /// Its ElevatorDoors as (chamber, stop).
    locked_lifts: Vec<(usize, usize)>,
}

fn scp_but_not_079(role: Role) -> bool {
    role.team() == Team::Scps && role != Role::Scp079
}

impl World {
    fn recontainer_announce(&mut self, tts: String, kill: bool, delay: bool, parts: Vec<Part>) {
        let payload = Payload::translated(tts, parts);
        let mut a = Announcement::new(payload, 0., 1.);
        if kill {
            a.variant = Variant::Recontain079(if delay { 3. } else { 0. });
        }
        self.cassie_queue(a);
    }

    fn computer_count(&self) -> usize {
        self.hub_ids()
            .into_iter()
            .filter(|&id| self.current_role(id).is_some_and(|r| r.role == Role::Scp079))
            .count()
    }

    /// Scp079Recontainer.Recontain.
    fn recontain(&mut self, delay: bool) {
        if self.layout.recontainer.already_recontained {
            return;
        }
        self.recontainer_announce(COUNTDOWN.into(), true, delay, vec![Part::new(subtitle::OVERCHARGE_IN)]);
        self.layout.recontainer.already_recontained = true;
    }

    /// Scp079Recontainer.Update (RefreshActivator, RefreshAmount and the unlock stopwatch).
    pub(crate) fn update_recontainer(&mut self, dt: f32) {
        // RefreshActivator.
        if self.activator_glass().0 {
            self.recontain(false);
        }
        if !self.layout.recontainer.already_recontained {
            let engaged = self.engaged_generators();
            if engaged > self.layout.recontainer.prev_engaged {
                self.recontainer_status(engaged);
                self.layout.recontainer.prev_engaged = engaged;
            }
        }
        if let Some(elapsed) = &mut self.layout.recontainer.unlock_elapsed {
            *elapsed += dt;
            if *elapsed > LOCKDOWN_DURATION {
                self.layout.recontainer.unlock_elapsed = None;
                self.end_overcharge();
            }
        }
    }

    /// Scp079Recontainer.UpdateStatus.
    fn recontainer_status(&mut self, engaged: usize) {
        if self.warhead.detonated {
            return;
        }
        let count = self.scp079_generator_count();
        let mut text = PROGRESS.replace("{0}", &engaged.to_string()).replace("{1}", &count.to_string());
        let mut parts = vec![Part {
            kind: subtitle::GENERATORS_ACTIVATED,
            data: vec![Some(engaged.to_string()), Some(count.to_string())],
        }];
        if engaged >= count {
            self.layout.recontainer.containment_unlocked = true;
            text.push_str(ALL_ACTIVATED);
            let locked = self.computer_count() > 0;
            self.containment_gates(true, locked);
            for name in super::generators::GATES {
                if let Some(i) = self.doors.named(name) {
                    self.door_set_scp106_passable(i, true);
                }
            }
            parts.push(Part::new(subtitle::ALL_GENERATORS_ENGAGED));
        }
        self.recontainer_announce(text, false, false, parts);
    }

    /// Scp079Recontainer.OnServerRoleChanged (PlayerRoleManager.OnServerRoleSet).
    pub(crate) fn recontainer_role_set(&mut self, srv: &mut Server, id: u32, new_role: Role) {
        if new_role != Role::Spectator
            || !self.current_role(id).is_some_and(|r| scp_but_not_079(r.role))
            || self.computer_count() == 0
            || self.hub_ids().into_iter().any(|h| {
                h != id && self.current_role(h).is_some_and(|r| scp_but_not_079(r.role))
            })
        {
            return;
        }
        self.containment_gates(true, true);
        self.recontain(true);
        self.engage_all_generators(srv);
    }

    /// Scp079Recontainer.BeginOvercharge (Cassie079RecontainAnnouncement callback).
    pub(crate) fn begin_overcharge(&mut self, srv: &mut Server) {
        self.layout.recontainer.success = self.try_kill_079(srv);
        let in_progress = self.warhead_in_progress();
        let gates: Vec<usize> = super::generators::GATES.iter().filter_map(|n| self.doors.named(n)).collect();
        for i in 0..self.doors.list.len() {
            let d = &self.doors.list[i];
            let basic = matches!(d.kind, Kind::Breakable | Kind::Pryable | Kind::NonInteractable);
            if basic && d.policy.required == 0 && d.in_zone(2) && !gates.contains(&i) {
                let target = d.vars.target && in_progress;
                self.door_set_target(i, target);
                self.door_change_lock(i, lock::NO_POWER, true);
                if !self.layout.recontainer.locked_doors.contains(&i) {
                    self.layout.recontainer.locked_doors.push(i);
                }
            }
        }
        // ElevatorDoors are BasicDoors too.
        for (index, level) in self.lift_doors_in_zone(2) {
            self.lock_lift_door(index, level, in_progress);
            if !self.layout.recontainer.locked_lifts.contains(&(index, level)) {
                self.layout.recontainer.locked_lifts.push((index, level));
            }
        }
        self.flicker_zone(2, LOCKDOWN_DURATION);
        self.containment_gates(true, false);
        self.layout.recontainer.unlock_elapsed = Some(0.);
    }

    /// Scp079Recontainer.EndOvercharge.
    fn end_overcharge(&mut self) {
        if !self.layout.recontainer.success {
            self.recontainer_announce(FAILURE.into(), false, false, vec![Part::new(subtitle::OPERATIONAL_MODE)]);
        }
        for i in self.layout.recontainer.locked_doors.clone() {
            self.door_change_lock(i, lock::NO_POWER, false);
        }
        for (index, level) in self.layout.recontainer.locked_lifts.clone() {
            self.release_lift_door(index, level);
        }
    }

    /// Scp079Recontainer.TryKill079.
    fn try_kill_079(&mut self, srv: &mut Server) -> bool {
        let attacker = self.activator_glass().1;
        let activator = attacker.as_ref().and_then(|a| a.hub).map(Player);
        let handler = match attacker {
            Some(attacker) => DamageHandler::recontainment(attacker),
            None => DamageHandler::universal(-1., RECONTAINED),
        };
        let mut result = false;
        for id in self.hub_ids() {
            let player = Player(id);
            if self.current_role(id).is_some_and(|r| r.role == Role::Scp079)
                && allowed!(self, srv, Scp079Recontaining { player, activator })
            {
                result = true;
                self.deal_damage(srv, id, handler.clone());
                tell!(self, srv, Scp079Recontained { player, activator });
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[tokio::test]
    async fn generator_progress_unlocks_gates_and_queues_cassie() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let (w, srv) = (&mut l.world, &mut l.server);
        w.layout.structures.started -= 1.;
        w.update_structures(srv);
        w.update_recontainer(0.);
        assert!(w.cassie.queue.is_empty());
        let total = w.scp079_generator_count();
        assert!(total >= 2);
        w.force_engaged(1);
        w.update_recontainer(0.);
        let a = w.cassie.queue.pop().unwrap();
        assert_eq!(
            a.payload.content,
            format!("$spacing_0.8 1 $spacing_0.8 outof $spacing_0.8 {total} generators activated")
        );
        w.force_engaged(total);
        w.update_recontainer(0.);
        let a = w.cassie.queue.pop().unwrap();
        assert!(a.payload.content.ends_with(ALL_ACTIVATED));
        assert!(w.layout.recontainer.containment_unlocked);
        let gate = w.doors.named("079_FIRST").unwrap();
        assert!(w.doors.list[gate].vars.target);
    }

    #[tokio::test]
    async fn breaking_the_activator_glass_recontains_for_the_last_attacker() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, computer) = (l.players[0], l.players[1]);
        l.world.generate_layout(&mut l.server, 1);
        l.set_role(a, Role::NtfCaptain);
        l.set_role(computer, Role::Scp079);
        let attacker = l.world.footprint(a);
        let glass = l.world.activator_index();
        assert_eq!(l.world.window_health(glass), 5.);
        l.world.update_recontainer(0.);
        assert!(!l.world.layout.recontainer.already_recontained);
        assert!(l.world.damage_window(&mut l.server, glass, 5., Some(&attacker)));
        l.world.update_recontainer(0.);
        assert!(l.world.layout.recontainer.already_recontained);
        l.world.begin_overcharge(&mut l.server);
        assert!(l.world.layout.recontainer.success);
        assert_eq!(l.world.current_role(computer).unwrap().role, Role::Spectator);
    }

    #[tokio::test]
    async fn overcharge_locks_heavy_doors_and_fails_without_computer() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let (w, srv) = (&mut l.world, &mut l.server);
        w.begin_overcharge(srv);
        let locked = w.layout.recontainer.locked_doors.clone();
        assert!(!locked.is_empty());
        assert!(locked.iter().all(|&i| w.doors.list[i].vars.locks & lock::NO_POWER != 0));
        w.update_recontainer(LOCKDOWN_DURATION + 0.1);
        assert!(locked.iter().all(|&i| w.doors.list[i].vars.locks & lock::NO_POWER == 0));
        let a = w.cassie.queue.pop().unwrap();
        assert_eq!(a.payload.content, FAILURE);
        // The doors of the lifts in the zone shut, and the one with a waiting
        // chamber opens again.
        let lifts = w.layout.recontainer.locked_lifts.clone();
        assert!(!lifts.is_empty());
        for &(index, level) in &lifts {
            assert_eq!(w.lift_door(index, level), (w.layout.elevators[index].at(level), 0));
        }
        assert!(lifts.iter().any(|&(index, level)| w.layout.elevators[index].at(level)));
        w.begin_overcharge(srv);
        for &(index, level) in &lifts {
            assert_eq!(w.lift_door(index, level), (false, lock::NO_POWER));
        }
    }
}
