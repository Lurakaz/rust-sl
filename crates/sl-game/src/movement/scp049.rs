//! SCP-049's call, sense and touch, plus SCP-049-2 spawn and bloodlust.
use crate::HashSet;
use super::{MovementEffect, PlayerId, PlayerRoleManager, Role, World};
use crate::{
    damage::{DamageHandler, Footprint, Kind, KILL},
    layout::{geometry, settings},
    roles::is_enemy,
    state::PlayerEffectsController,
    subroutines::{AbilityCooldown, Recipients},
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{NetworkReader, WireWrite};
use sl_plugin::api::Player;

mod corpses;
mod zombie;
pub(super) use corpses::CorpseAction;

pub(super) const CALL: &str = "Scp049CallAbility";
pub(super) const SENSE: &str = "Scp049SenseAbility";
const ATTACK: &str = "Scp049AttackAbility";
const BLOODLUST: &str = "ZombieBloodlustAbility";

#[derive(Default)]
pub(super) struct Doctor {
    indicators: Vec<u32>,
    last_indicator: Option<(u8, u32)>,
    call_active: bool,
    pub(super) call: AbilityCooldown,
    marker: AbilityCooldown,
    target: Option<u32>,
    pub(super) sense: AbilityCooldown,
    tracking: AbilityCooldown,
    dead_targets: HashSet<u32>,
    special: HashSet<u32>,
    attack: AbilityCooldown,
    instant: bool,
    sensed: bool,
}

#[derive(Default)]
pub(super) struct Bloodlust {
    growl: AbilityCooldown,
    last_growl: super::SpawnPoint,
    sound: u8,
    pub(super) attack: crate::subroutines::TolerantAbilityCooldown,
    attack_result: Option<u8>,
    pub(super) simulated_until: f64,
    looking: bool,
    timer: f32,
    active: bool,
    speed_timer: f32,
}

pub(super) struct Cardiac {
    attacker: Footprint,
    duration: f32,
    tick: f32,
}

impl Bloodlust {
    pub(super) fn spawn() -> Self {
        Self {
            attack_result: Some(0),
            ..Default::default()
        }
    }
}

impl World {
    pub(super) fn disclose_049(
        &self,
        srv: &mut Server,
        id: u32,
        class: &str,
        audience: Recipients,
    ) {
        if matches!(class, CALL | SENSE | ATTACK) {
            self.sync_doctor(srv, id, class, audience);
            return;
        }
        let m = &self.movement.motors[&id];
        self.server_send_rpc(srv, id, class, audience, |w| match class {
            "Scp049ResurrectIndicators" => {
                let doctor = &self.movement.doctors[&id];
                if let Some((mode, net)) = doctor.last_indicator {
                    w.write_u8(mode);
                    w.write_u32(net);
                } else {
                    w.write_u8(0);
                    for &net in &doctor.indicators {
                        w.write_u32(net);
                    }
                }
            }
            "Scp049ResurrectAbility" | "ZombieConsumeAbility" => m.corpse.write(self, w, 0),
            "ZombieAudioPlayer" => {
                let b = &m.bloodlust;
                w.write_u8(b.sound);
                if b.last_growl.waypoint == 0 {
                    self.layout
                        .relative([0.; 3], 0.)
                        .unwrap_or_default()
                        .write_position(w);
                } else {
                    b.last_growl.write_position(w);
                }
            }
            "ZombieAttackAbility" => {
                if let Some(result) = m.bloodlust.attack_result {
                    w.write_u8(result);
                }
            }
            BLOODLUST => w.write_bool(m.bloodlust.looking),
            _ => {}
        });
    }

    pub(crate) fn doctor_role_change(
        &mut self,
        id: u32,
        previous: Role,
        role: &mut PlayerRoleManager,
    ) {
        self.movement.doctors.remove(&id);
        if previous == Role::Scp0492 && matches!(role.role, Role::Spectator | Role::Overwatch) {
            self.movement.dead_zombies.insert(id);
        } else {
            self.movement.dead_zombies.remove(&id);
        }
        if role.role == Role::Scp049 {
            self.movement.doctors.insert(id, Doctor::default());
        }
        if role.role.is_human() || role.role == Role::Overwatch {
            self.movement.resurrections.remove(&id);
        }
        if role.role == Role::Scp0492 {
            let special = self
                .movement
                .doctors
                .values()
                .any(|d| d.special.contains(&id));
            let count = self.movement.resurrections.entry(id).or_default();
            // ZombieRole prefab: special HP, normal HP and _revivesModifier.
            let mut health = if special { 600f32 } else { 400f32 };
            for _ in 0..*count {
                health *= 0.9;
                if health < 5. {
                    break;
                }
            }
            role.zombie_health = (health / 10.).round_ties_even() as u16 * 10;
            role.confirm_revive = *count == 0;
            *count = count.saturating_add(1);
        }
        for doctor in self.movement.doctors.values_mut() {
            if role.role.is_human() || role.role == Role::Scp0492 {
                doctor.dead_targets.remove(&id);
            }
            if matches!(previous, Role::Spectator | Role::Overwatch) && role.role != Role::Scp0492 {
                doctor.special.remove(&id);
            }
        }
    }

    /// Scp049ResurrectAbility.GetResurrectionsNumber.
    pub(crate) fn resurrections(&self, id: u32) -> i32 {
        self.movement.resurrections.get(&id).map_or(0, |&n| n as i32)
    }

    pub(crate) fn refuse_revive(&mut self, id: u32) {
        if let Some(count) = self.movement.resurrections.get_mut(&id) {
            *count = count.saturating_add(2);
        }
    }

    pub(crate) fn near_doctor_call(&self, srv: &Server, zombie: u32) -> bool {
        let Some(pos) = srv.identity(zombie).map(|i| Vector::from(i.position)) else {
            return false;
        };
        self.movement.doctors.iter().any(|(&id, doc)| {
            doc.call_active
                && !doc.marker.is_ready(srv.local_time())
                && srv
                    .identity(id)
                    .is_some_and(|i| (Vector::from(i.position) - pos).norm_squared() <= 100.)
        })
    }

    pub(super) fn sync_doctor(&self, srv: &mut Server, id: u32, class: &str, audience: Recipients) {
        let Some(doc) = self.movement.doctors.get(&id) else {
            return;
        };
        self.server_send_rpc(srv, id, class, audience, |w| match class {
            CALL => {
                doc.call.write(w);
                doc.marker.write(w);
            }
            SENSE => {
                PlayerId(doc.target.and_then(|v| self.player_id(v)).unwrap_or(0))
                    .write_to(w)
                    .unwrap();
                doc.sense.write(w);
                doc.tracking.write(w);
            }
            ATTACK => {
                doc.attack.write(w);
                w.write_bool(doc.instant);
                w.write_bool(doc.sensed);
            }
            _ => unreachable!(),
        });
    }

    pub(crate) fn doctors_killed_target(&mut self, srv: &mut Server, victim: u32) {
        for id in self.hub_ids() {
            let Some(doc) = self.movement.doctors.get_mut(&id) else {
                continue;
            };
            if doc.target != Some(victim) {
                continue;
            }
            doc.dead_targets.insert(victim);
            doc.special.insert(victim);
            doc.sense.trigger(srv.local_time(), 25.);
            doc.target = None;
            // Kill retains the tracking duration, unlike ServerLoseTarget.
            self.sync_doctor(srv, id, SENSE, Recipients::Ready);
            tell!(self, srv, Scp049KilledTarget { player: Player(id), target: Player(victim) });
        }
    }

    fn lose_target(&mut self, srv: &mut Server, id: u32) {
        let Some(doc) = self.movement.doctors.get_mut(&id) else {
            return;
        };
        let lost = doc.target.take();
        doc.sense.trigger(srv.local_time(), 25.);
        doc.tracking.clear();
        self.sync_doctor(srv, id, SENSE, Recipients::Ready);
        if let Some(target) = lost {
            tell!(self, srv, Scp049LostTarget { player: Player(id), target: Player(target) });
        }
    }

    pub(super) fn tick_doctor(&mut self, srv: &mut Server, id: u32) {
        self.update_indicators(srv, id);
        let Some(doc) = self.movement.doctors.get_mut(&id) else {
            return;
        };
        let now = srv.local_time();
        if doc.call_active && doc.marker.is_ready(now) {
            doc.call_active = false;
            doc.call.trigger(now, 45.);
            self.sync_doctor(srv, id, CALL, Recipients::Ready);
        }
        let doc = &self.movement.doctors[&id];
        if let Some(target) = doc.target {
            let valid = self
                .current_role(target)
                .is_some_and(|r| is_enemy(Role::Scp049.team(), r.role.team()))
                && self.movement.active(target)
                && !doc.tracking.is_ready(now);
            if !valid || !self.validate_visibility(srv, id, target).0 {
                self.lose_target(srv, id);
            }
        }
        let chasing = self.movement.doctors[&id].target.is_some();
        if let Some(m) = self.movement.motors.get_mut(&id) {
            m.speeds[2..4]
                .fill(settings(Role::Scp049).unwrap().speeds[if chasing { 3 } else { 2 }]);
        }
    }

    pub(crate) fn doctor_input(
        &mut self,
        srv: &mut Server,
        id: u32,
        class: &str,
        reader: &mut NetworkReader<'_>,
    ) {
        let Some(doc) = self.movement.doctors.get(&id) else {
            return;
        };
        let now = srv.local_time();
        let player = Player(id);
        if class == CALL {
            if doc.call_active || !doc.call.is_ready(now) || !allowed!(self, srv, Scp049UsingCall { player }) {
                return;
            }
            let doc = self.movement.doctors.get_mut(&id).unwrap();
            doc.marker.trigger(now, 20.);
            doc.call_active = true;
            self.sync_doctor(srv, id, CALL, Recipients::Ready);
            tell!(self, srv, Scp049UsedCall { player });
            return;
        }
        let Ok(target) = self.read_hub(reader) else {
            return;
        };
        if class == SENSE {
            if !doc.sense.is_ready(now) || !doc.tracking.is_ready(now) {
                return;
            }
            self.movement.doctors.get_mut(&id).unwrap().target = None;
            if target.is_none() {
                if !allowed!(self, srv, Scp049UsingSense { player, target: None }) {
                    return;
                }
                self.movement
                    .doctors
                    .get_mut(&id)
                    .unwrap()
                    .sense
                    .trigger(now, 2.5);
                self.sync_doctor(srv, id, SENSE, Recipients::Ready);
                tell!(self, srv, Scp049UsedSense { player, target: None });
                return;
            }
        }
        let Some(target) = target else { return };
        let Some(m) = self.movement.motors.get(&target) else {
            return;
        };
        if !self
            .current_role(target)
            .is_some_and(|r| is_enemy(Role::Scp049.team(), r.role.team()))
        {
            return;
        }
        if class == SENSE {
            let Some(camera) = self.camera(srv, target) else {
                return;
            };
            if !self.sees(srv, id, camera, m.body().1, 350., geometry::VISION) {
                return;
            }
            if !allowed!(self, srv, Scp049UsingSense { player, target: Some(Player(target)) }) {
                return;
            }
            let doc = self.movement.doctors.get_mut(&id).unwrap();
            doc.tracking.trigger(now, 20.);
            doc.target = Some(target);
            self.sync_doctor(srv, id, SENSE, Recipients::Ready);
            tell!(self, srv, Scp049UsedSense { player, target: Some(Player(target)) });
            return;
        }

        if !self.movement.doctors[&id].attack.is_ready(now)
            || self.movement.motors[&id].corpse.active()
        {
            return;
        }
        let Some(origin) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let Some(pos) = srv.identity(target).map(|i| i.position) else {
            return;
        };
        let point = m.trace.closest(&self.layout, pos, origin, 0.4, None, true);
        if (Vector::from(point) - Vector::from(origin)).norm() >= 1.728
            || self
                .layout
                .scene
                .obstructed(origin, point, geometry::MOVEMENT)
        {
            return;
        }
        let instant = self
            .get::<PlayerEffectsController>(target, 2)
            .unwrap()
            .values[MovementEffect::CardiacArrest as usize]
            != 0;
        let hub = Player(target);
        let Some(asked) = ask!(self, srv, Scp049Attacking { player, target: hub, instant_kill: instant }) else {
            return;
        };
        let instant = asked.instant_kill;
        let doc = self.movement.doctors.get_mut(&id).unwrap();
        doc.attack.trigger(now, 1.5);
        doc.instant = instant;
        doc.sensed = doc.target == Some(target);
        let attacker = self.footprint(id);
        if instant {
            self.deal_damage(
                srv,
                target,
                DamageHandler::new(Kind::Scp049(0), KILL, attacker),
            );
        } else if !self.spawn_protected(target) {
            self.movement.motors.get_mut(&target).unwrap().cardiac = Some(Cardiac {
                attacker,
                duration: 21.,
                tick: 0.,
            });
            self.set_movement_effect(target, MovementEffect::CardiacArrest, 1);
        }
        if self.movement.doctors[&id]
            .target
            .is_some_and(|v| v != target)
        {
            self.lose_target(srv, id);
        }
        self.sync_doctor(srv, id, ATTACK, Recipients::Ready);
        self.hitmarker(srv, id, false);
        tell!(self, srv, Scp049Attacked { player, target: hub, instant_kill: instant });
    }

    pub(super) fn tick_cardiac(&mut self, srv: &mut Server, id: u32, dt: f32) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let Some(cardiac) = m.cardiac.as_mut() else {
            return;
        };
        cardiac.duration -= dt;
        if cardiac.duration <= 0. {
            m.cardiac = None;
            self.set_movement_effect(id, MovementEffect::CardiacArrest, 0);
            return;
        }
        cardiac.tick -= dt;
        if cardiac.tick <= 0. {
            cardiac.tick += 1.;
            let h = DamageHandler::new(Kind::Scp049(1), 8., cardiac.attacker.clone());
            self.deal_damage(srv, id, h);
        }
    }

    pub(super) fn tick_bloodlust(&mut self, srv: &mut Server, id: u32, dt: f32, ids: &[u32]) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let b = &mut m.bloodlust;
        if b.growl.is_ready(srv.local_time()) {
            let delay = crate::unity_random::stream().float(11.25, 7.5);
            b.growl.trigger(srv.local_time(), f64::from(delay));
            b.sound = u8::from(b.looking);
            b.last_growl = srv
                .identity(id)
                .and_then(|i| self.layout.relative(i.position, 0.))
                .unwrap_or_default();
            // ZombieAudioPlayer._sounds is empty on both server prefabs.
        }
        let looking = b.simulated_until > srv.local_time()
            || ids.iter().any(|&target| {
                let Some(m) = self.movement.motors.get(&target) else {
                    return false;
                };
                self.current_role(target).is_some_and(|r| r.role.is_human())
                    && !m.modifiers.invisible
                    && srv.identity(target).is_some_and(|t| {
                        self.sees(
                            srv,
                            id,
                            t.position.into(),
                            m.body().1,
                            350.,
                            geometry::VISION,
                        )
                    })
            });
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let b = &mut m.bloodlust;
        b.looking = looking;
        b.timer = (b.timer + if looking { dt } else { -dt }).clamp(0., 5.);
        if b.timer > 0.3 {
            b.active = true;
        } else if b.timer == 0. {
            b.active = false;
        }
        b.speed_timer += dt;
        if b.speed_timer >= 1. {
            b.speed_timer = 0.;
            let speeds = settings(Role::Scp0492).unwrap().speeds;
            let speed =
                (m.speeds[2] + if b.active { 0.125 } else { -0.25 }).clamp(speeds[2], speeds[3]);
            m.speeds[2..4].fill(speed);
        }
        self.server_send_rpc(srv, id, BLOODLUST, Recipients::Ready, |w| {
            w.write_bool(looking)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        stats::StatId,
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    fn trigger(l: &mut Lobby, id: u32, index: u8, payload: &[u8]) {
        l.world.process_subroutine(
            &mut l.server,
            id,
            Received {
                index,
                target: 0,
                role: Role::Scp049 as i8,
                payload: payload.to_vec(),
            },
        );
    }

    #[tokio::test]
    async fn call_marker_and_zombie_shield_track_duration_and_radius() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (doc, z) = (l.players[0], l.players[1]);
        l.set_role(doc, Role::Scp049);
        l.set_role(z, Role::Scp0492);
        l.server.begin_frame();
        let now = l.server.local_time();
        l.drain();
        trigger(&mut l, doc, 5, &[]);
        trigger(&mut l, doc, 5, &[]);
        let player = l.world.player_id(doc).unwrap() as u8;
        let code = sl_mirror::message_id(MESSAGE).to_le_bytes();
        let mut packet = vec![code[0], code[1], 5, player, 5, 32];
        packet.extend([0; 16]);
        packet.extend((now + 20.).to_le_bytes());
        packet.extend(now.to_le_bytes());
        assert_eq!(l.outgoing(z, MESSAGE), [packet]);
        l.server.identity_mut(doc).unwrap().position = [0.; 3];
        l.server.identity_mut(z).unwrap().position = [10., 0., 0.];
        assert_eq!(l.world.hume_provider(&l.server, z), (100., 20.));
        l.server.identity_mut(z).unwrap().position[0] = 10.01;
        assert_eq!(l.world.hume_provider(&l.server, z), (100., 0.));
        l.world
            .movement
            .doctors
            .get_mut(&doc)
            .unwrap()
            .marker
            .next_use = now;
        l.world.tick_doctor(&mut l.server, doc);
        trigger(&mut l, doc, 5, &[]);
        assert_eq!(l.world.movement.doctors[&doc].call.next_use, now + 45.);
        assert!(!l.world.movement.doctors[&doc].call_active);
    }

    #[tokio::test]
    async fn plugins_hear_when_the_doctor_loses_the_target() {
        use sl_plugin::events::Scp049LostTarget;
        let mut l = Lobby::new(2, Default::default()).await;
        let (doc, human) = (l.players[0], l.players[1]);
        l.set_role(doc, Role::Scp049);
        l.set_role(human, Role::ClassD);
        let spy = crate::plugins::tests::Spy::new(&mut l);
        l.server.identity_mut(doc).unwrap().position = [0.; 3];
        l.server.identity_mut(human).unwrap().position = [0., 0., 1.];
        let target = l.world.player_id(human).unwrap() as u8;
        trigger(&mut l, doc, 4, &[target]);
        assert_eq!(l.world.movement.doctors[&doc].target, Some(human));
        l.set_role(human, Role::Spectator);
        l.world.tick_doctor(&mut l.server, doc);
        l.world.tick_doctor(&mut l.server, doc);
        let lost = spy.took::<Scp049LostTarget>();
        assert_eq!((lost.len(), lost[0].player, lost[0].target), (1, Player(doc), Player(human)));
    }

    #[tokio::test]
    async fn sense_touch_arrest_and_special_zombie_lifecycle() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (doc, human) = (l.players[0], l.players[1]);
        l.set_role(doc, Role::Scp049);
        l.set_role(human, Role::ClassD);
        l.server.identity_mut(doc).unwrap().position = [0.; 3];
        l.server.identity_mut(human).unwrap().position = [0., 0., -1.];
        let target = l.world.player_id(human).unwrap() as u8;
        l.drain();
        trigger(&mut l, doc, 4, &[255]); // incomplete recyclable id
        trigger(&mut l, doc, 4, &[target]); // behind the camera
        assert!(l.outgoing(human, MESSAGE).is_empty());
        l.server.identity_mut(human).unwrap().position = [0., 0., 1.];
        trigger(&mut l, doc, 4, &[target]);
        let mut sense = vec![target];
        sense.extend([0; 16]);
        sense.extend(20f64.to_le_bytes());
        sense.extend([0; 8]);
        assert_eq!(&l.outgoing(human, MESSAGE)[0][6..], sense);
        trigger(&mut l, doc, 2, &[target]);
        let mut attack = 1.5f64.to_le_bytes().to_vec();
        attack.extend([0; 8]);
        attack.extend([0, 1]);
        assert_eq!(&l.outgoing(human, MESSAGE)[0][6..], attack);
        assert_eq!(
            &l.outgoing(doc, "Hitmarker+HitmarkerMessage")[0][2..],
            &[100, 0, 1, 0, 0, 0]
        );
        l.world.tick_cardiac(&mut l.server, human, 0.02);
        assert_eq!(l.world.stats(human).unwrap().cur(StatId::Health), 92.);
        trigger(&mut l, doc, 2, &[target]);
        assert!(!l.world.is_dead(human));
        l.world
            .movement
            .doctors
            .get_mut(&doc)
            .unwrap()
            .attack
            .next_use = 0.;
        trigger(&mut l, doc, 2, &[target]);
        assert!(l.world.is_dead(human));
        let state = &l.world.movement.doctors[&doc];
        assert!(state.target.is_none() && state.dead_targets.contains(&human));
        assert_eq!((state.sense.next_use, state.tracking.next_use), (25., 20.));
        l.set_role(human, Role::Scp0492);
        assert_eq!(l.world.stats(human).unwrap().max(StatId::Health), 600.);
        assert!(l.world.current_role(human).unwrap().confirm_revive);
        l.set_role(human, Role::Spectator);
        l.set_role(human, Role::Scp0492);
        assert_eq!(l.world.stats(human).unwrap().max(StatId::Health), 540.);
        assert!(!l.world.current_role(human).unwrap().confirm_revive);
        l.set_role(human, Role::ClassD);
        assert!(!l.world.movement.resurrections.contains_key(&human));
    }
}
