//! EnvironmentalAlarmSync with its two triggers, and the sinkholes placed by
//! HazardsDistributor.
use super::in_area;
use crate::{
    damage::DamageHandler, layout::geometry::Pose, movement::MovementEffect, roles::Team, state::Alarm, World,
};
use sl_core::{Identity, Server};
use sl_plugin::api::{Hazard, Player};
use std::collections::BTreeMap;

/// AlarmTriggerBase.MaxTriggerMeters.
const TRIGGER_RANGE: f32 = 20.;
/// DeathAlarmTrigger.Duration and ExplosionAlarmTrigger.Duration.
const ALARM_DURATION: f32 = 20.;
/// Sinkhole, with the SinkholeEnvironmentalHazard fields of its prefab.
const SINKHOLE_ASSET: u32 = 3539746802;
const MAX_DISTANCE: f32 = 4.5;
const MAX_HEIGHT_DISTANCE: f32 = 1.28;

struct Siren {
    net: u32,
    component: usize,
    /// AlarmTriggerBase.RoomPosition.
    room: [f32; 3],
    /// EnvironmentalAlarmSync._timeLeft.
    left: f32,
}

struct Sinkhole {
    source: [f32; 3],
    affected: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct MapHazards {
    alarms: Vec<Siren>,
    sinkholes: BTreeMap<u32, Sinkhole>,
}
impl MapHazards {
    pub(super) fn sinkhole(&self, net: u32) -> Option<[f32; 3]> {
        self.sinkholes.get(&net).map(|s| s.source)
    }
    pub(super) fn sinkhole_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.sinkholes.keys().copied()
    }
    pub(super) fn forget_sinkhole(&mut self, net: u32) {
        self.sinkholes.remove(&net);
    }
}

impl World {
    pub(crate) fn bind_alarm(&mut self, net: u32, component: usize, room: Pose) {
        let room = room.translation.vector.into();
        self.hazards.map.alarms.push(Siren { net, component, room, left: 0. });
    }

    /// AlarmTriggerBase.ServerTriggerAlarm of every alarm whose room is near.
    pub(super) fn trigger_alarms(&mut self, position: [f32; 3]) {
        for alarm in &mut self.hazards.map.alarms {
            let distance: f32 = (0..3).map(|i| (alarm.room[i] - position[i]).powi(2)).sum();
            if distance <= TRIGGER_RANGE * TRIGGER_RANGE {
                alarm.left += ALARM_DURATION;
            }
        }
    }

    /// DeathAlarmTrigger.HandlePlayerDied: guards and scientists may kill.
    pub(crate) fn alarm_player_died(&mut self, srv: &Server, id: u32, h: &DamageHandler) {
        let attacker = h.attacker.hub.filter(|_| h.kind.has_attacker());
        let team = attacker.and_then(|a| self.current_role(a)).map(|r| r.role.team());
        if team.is_none_or(|t| matches!(t, Team::FoundationForces | Team::Scientists)) || !self.movement.active(id) {
            return;
        }
        if let Some(position) = srv.identity(id).map(|i| i.position) {
            self.trigger_alarms(position);
        }
    }

    /// EnvironmentalAlarmSync.ProcessActivity.
    fn update_alarms(&mut self, dt: f32) {
        for i in 0..self.hazards.map.alarms.len() {
            let alarm = &mut self.hazards.map.alarms[i];
            alarm.left = (alarm.left - dt).max(0.);
            let (net, component, enabled) = (alarm.net, alarm.component, alarm.left > 0.);
            if self.get::<Alarm>(net, component).is_some_and(|a| a.enabled != enabled) {
                self.edit::<Alarm>(net, component, 1).enabled = enabled;
            }
        }
    }

    /// HazardsDistributor.PlaceSpawnables.
    pub(crate) fn distribute_hazards(&mut self, srv: &mut Server) {
        let chance = self.auth.config.sinkhole_spawn_chance;
        for (position, rotation) in self.layout.sinkhole_spawnpoints() {
            if chance > crate::unity_random::stream().int(0, 100) as f32 {
                self.spawn_sinkhole(srv, position, rotation);
            }
        }
    }

    fn spawn_sinkhole(&mut self, srv: &mut Server, source: [f32; 3], rotation: [f32; 4]) -> Option<u32> {
        let (meta, _) = crate::death::prefab_meta(SINKHOLE_ASSET)?;
        self.layout.pending = Some(vec![crate::world::Component::new(Hole)]);
        let identity = Identity::new(SINKHOLE_ASSET, 0, meta)
            .with_transform(source, rotation)
            .named("Sinkhole(Clone)");
        let net = srv.spawn(identity, None, self);
        self.hazards.map.sinkholes.insert(net, Sinkhole { source, affected: Vec::new() });
        Some(net)
    }

    /// SinkholeEnvironmentalHazard.OnEnter, OnStay and OnExit.
    fn set_sinking(&mut self, id: u32) {
        self.enable_hazard_effect(id, MovementEffect::Sinkhole as usize, 1.);
    }

    /// EnvironmentalHazard.OnRoleChanged.
    pub(super) fn sinkholes_role_changed(&mut self, id: u32) {
        let mut left = Vec::new();
        for (&net, hole) in &mut self.hazards.map.sinkholes {
            if hole.affected.contains(&id) {
                hole.affected.retain(|&v| v != id);
                left.push(net);
            }
        }
        for net in left {
            self.set_sinking(id);
            self.tell_left_hazard(net, id);
        }
    }

    /// EnvironmentalHazard.UpdateTargets of the sinkholes.
    pub(super) fn update_map_hazards(&mut self, srv: &mut Server, ids: &[u32], dt: f32) {
        self.update_alarms(dt);
        if self.hazards.map.sinkholes.is_empty() {
            return;
        }
        let players: Vec<_> = ids
            .iter()
            .filter(|&&id| self.movement.active(id))
            .filter_map(|&id| Some((id, srv.identity(id)?.position, self.hazard_ignores(id))))
            .collect();
        let mut sinking = Vec::new();
        let (mut entering, mut left) = (Vec::new(), Vec::new());
        for (&net, hole) in &mut self.hazards.map.sinkholes {
            for &(id, at, ignored) in &players {
                let affected = hole.affected.contains(&id);
                if in_area(hole.source, at, MAX_DISTANCE, MAX_HEIGHT_DISTANCE) {
                    if !affected && ignored {
                        continue;
                    }
                    if !affected {
                        entering.push((net, id));
                        continue;
                    }
                } else if affected {
                    hole.affected.retain(|&v| v != id);
                    left.push((net, id));
                } else {
                    continue;
                }
                sinking.push(id);
            }
        }
        for (net, id) in entering {
            let (player, hazard) = (Player(id), Hazard(net));
            if !allowed!(self, srv, PlayerEnteringHazard { player, hazard }) {
                continue;
            }
            if let Some(hole) = self.hazards.map.sinkholes.get_mut(&net) {
                hole.affected.push(id);
                sinking.push(id);
            }
            tell!(self, srv, PlayerEnteredHazard { player, hazard });
        }
        for id in sinking {
            self.set_sinking(id);
        }
        for (net, id) in left {
            self.tell_left_hazard(net, id);
        }
    }
}

/// SinkholeEnvironmentalHazard has no SyncVars.
struct Hole;
impl crate::world::Behaviour for Hole {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{damage::Kind, roles::RoleTypeId as Role, state::PlayerEffectsController, test_support::Lobby};

    #[tokio::test]
    async fn explosions_and_kills_by_intruders_sound_the_room_alarms() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else { unreachable!() };
        l.world.generate_layout(&mut l.server, 1);
        let w = &mut l.world;
        assert!(!w.hazards.map.alarms.is_empty());
        let (net, component, room) = {
            let s = &w.hazards.map.alarms[0];
            (s.net, s.component, s.room)
        };
        let on = |w: &World| w.get::<Alarm>(net, component).unwrap().enabled;
        w.hazards_exploded(&mut l.server, [room[0], room[1], room[2] + 21.]);
        w.update_map_hazards(&mut l.server, &[], 0.1);
        assert!(!on(w));
        // Every trigger adds its duration.
        for _ in 0..2 {
            w.hazards_exploded(&mut l.server, [room[0], room[1], room[2] + 19.]);
        }
        w.update_map_hazards(&mut l.server, &[], 39.);
        assert!(on(w));
        w.update_map_hazards(&mut l.server, &[], 1.1);
        assert!(!on(w));

        l.set_role(b, Role::ClassD);
        l.server.identity_mut(b).unwrap().position = room;
        for (role, expected) in [(Role::FacilityGuard, false), (Role::ChaosRifleman, true)] {
            l.set_role(a, role);
            let h = DamageHandler::new(Kind::Firearm(Default::default()), 1., l.world.footprint(a));
            l.world.alarm_player_died(&l.server, b, &h);
            l.world.update_map_hazards(&mut l.server, &[], 0.1);
            assert_eq!(on(&l.world), expected);
        }
    }

    #[tokio::test]
    async fn sinkholes_follow_their_config_and_spare_scps() {
        let config = sl_config::GameConfig { sinkhole_spawn_chance: 100., ..Default::default() };
        let mut l = Lobby::new(2, config).await;
        let [a, b] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::ClassD);
        l.set_role(b, Role::Scp173);
        l.world.generate_layout(&mut l.server, 1);
        l.world.distribute_hazards(&mut l.server);
        let points = l.world.layout.sinkhole_spawnpoints();
        assert!(!points.is_empty());
        assert_eq!(l.world.hazards.map.sinkholes.len(), points.len());
        for id in [a, b] {
            l.server.identity_mut(id).unwrap().position = points[0].0;
        }
        l.world.update_map_hazards(&mut l.server, &[a, b], 0.1);
        let sinking = |l: &Lobby, id| {
            l.world.get::<PlayerEffectsController>(id, 2).unwrap().values[MovementEffect::Sinkhole as usize]
        };
        assert_eq!((sinking(&l, a), sinking(&l, b)), (1, 0));
    }
}
