//! EnvironmentalHazard network objects spawned at runtime: SCP-173's
//! TantrumEnvironmentalHazard. Each keeps `AffectedPlayers` and runs
//! UpdateTargets every server frame like EnvironmentalHazard.Update.
mod map;
mod triggers;

use crate::{
    movement::MovementEffect,
    roles::{RoleTypeId as Role, SpawnPoint, Team},
    state::PlayerEffectsController,
    world::{Behaviour, Component},
    World,
};
use sl_core::{Identity, Server, RELIABLE};
use sl_mirror::{rpc::function_hash, sync, NetworkWriter, Result};
use sl_plugin::{api::{Hazard, HazardKind, Player}, events::PlayerLeftHazard};
use std::collections::BTreeMap;

/// TantrumObj, SnowPoop - TantrumObj (Christmas Scp173TantrumAbility variant).
pub(crate) const TANTRUM_ASSET: u32 = 1306864341;
pub(crate) const TANTRUM_CHRISTMAS_ASSET: u32 = 6069361;
/// TantrumObj prefab transform (the spawn message carries it before LateUpdate).
const TANTRUM_PREFAB_POSITION: [f32; 3] = [112.37923, 20.5, 205.21535];
/// TantrumObj (Brown Candy), Scp330Bag.TantrumPrefab.
const TANTRUM_CANDY_ASSET: u32 = 2157375951;
const CANDY_MAX_DISTANCE: f32 = 1.5;
const RPC_DESPAWN: &str = "System.Void Hazards.TantrumEnvironmentalHazard::RpcDespawn(System.Boolean)";
// Serialized TantrumEnvironmentalHazard fields (resources.assets 82200).
const MAX_DISTANCE: f32 = 2.;
const MAX_HEIGHT_DISTANCE: f32 = 0.55;
/// `_correctPosition` (GroundDecal under Offset) plus SourceOffset (0, 0.85, 0).
const SOURCE_FROM_ROOT: [f32; 3] = [0.2, -1.15 + 0.85, 0.];
const HAZARD_DURATION: f32 = 180.;
const DELAYED_DESTROY: f32 = 6.;
const EXPLOSION_HEIGHT: f32 = 5.;
const EXPLODE_DISTANCE: f32 = 5.25;

/// `[SyncVar] RelativePosition SynchronizedPosition` (dirty bit 1).
pub(crate) struct HazardPosition(pub SpawnPoint);
impl Behaviour for HazardPosition {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        sync::write_sync_vars(w, initial, 1, dirty, |_, w| {
            self.0.write_position(w);
            Ok(())
        })
    }
}

pub(crate) struct Tantrum {
    /// SynchronizedPosition as an absolute world position (transform root).
    pub root: [f32; 3],
    /// HauntedCandyBrown moves SourceOffset behind the player.
    pub offset: [f32; 3],
    pub max_distance: f32,
    pub elapsed: f32,
    pub destroyed: bool,
    pub sizzle: bool,
    pub destroy_in: Option<f32>,
    pub affected: Vec<u32>,
}
impl Tantrum {
    fn source(&self) -> [f32; 3] {
        std::array::from_fn(|i| self.root[i] + SOURCE_FROM_ROOT[i] + self.offset[i])
    }
    fn active(&self) -> bool {
        !self.destroyed
    }
}

#[derive(Default)]
pub(crate) struct Hazards {
    pub(crate) triggers: triggers::Triggers,
    pub(crate) map: map::MapHazards,
    pub tantrums: BTreeMap<u32, Tantrum>,
    pub clouds: BTreeMap<u32, crate::movement::Cloud>,
}

/// EnvironmentalHazard.IsInArea.
fn in_area(source: [f32; 3], target: [f32; 3], max: f32, height: f32) -> bool {
    if (target[1] - source[1]).abs() > height {
        return false;
    }
    let (dx, dz) = (source[0] - target[0], source[2] - target[2]);
    dx * dx + dz * dz <= max * max
}

impl World {
    /// Scp173TantrumAbility.ServerProcessCmd: Instantiate + SynchronizedPosition.
    pub(crate) fn spawn_tantrum(&mut self, srv: &mut Server, root: [f32; 3]) -> Option<u32> {
        let asset = if matches!(self.holiday, crate::Holiday::Christmas) {
            TANTRUM_CHRISTMAS_ASSET
        } else {
            TANTRUM_ASSET
        };
        self.instantiate_tantrum(srv, asset, root, [0.; 3], MAX_DISTANCE)
    }

    /// HauntedCandyBrown.ServerApplyEffects.
    pub(crate) fn spawn_candy_tantrum(&mut self, srv: &mut Server, root: [f32; 3], offset: [f32; 3]) -> Option<u32> {
        self.instantiate_tantrum(srv, TANTRUM_CANDY_ASSET, root, offset, CANDY_MAX_DISTANCE)
    }

    fn instantiate_tantrum(
        &mut self,
        srv: &mut Server,
        asset: u32,
        root: [f32; 3],
        offset: [f32; 3],
        max_distance: f32,
    ) -> Option<u32> {
        let (meta, _) = crate::death::prefab_meta(asset)?;
        let point = self.layout.relative(root, 0.).unwrap_or_default();
        self.layout.pending = Some(vec![Component::new(HazardPosition(point))]);
        let prefab = if asset == TANTRUM_ASSET {
            TANTRUM_PREFAB_POSITION
        } else {
            [0.; 3]
        };
        let identity = Identity::new(asset, 0, meta)
            .with_transform(prefab, [0., 0., 0., 1.])
            .named("TantrumObj(Clone)");
        let net = srv.spawn(identity, None, self);
        self.hazards.tantrums.insert(
            net,
            Tantrum {
                root,
                offset,
                max_distance,
                elapsed: 0.,
                destroyed: false,
                sizzle: false,
                destroy_in: None,
                affected: Vec::new(),
            },
        );
        Some(net)
    }

    /// The kind, the place and the owner of a hazard.
    pub(crate) fn hazard(&self, net: u32) -> Option<(HazardKind, [f32; 3], Option<u32>)> {
        if let Some(t) = self.hazards.tantrums.get(&net).filter(|t| t.active()) {
            return Some((HazardKind::Tantrum, t.root, None));
        }
        if let Some((source, owner)) = self.hazards.clouds.get(&net).map(|c| c.place()) {
            return Some((HazardKind::AmnesticCloud, source, Some(owner)));
        }
        self.hazards.map.sinkhole(net).map(|source| (HazardKind::Sinkhole, source, None))
    }
    pub(crate) fn hazard_ids(&self) -> Vec<u32> {
        let tantrums = self.hazards.tantrums.iter().filter(|t| t.1.active()).map(|t| *t.0);
        tantrums.chain(self.hazards.clouds.keys().copied()).chain(self.hazards.map.sinkhole_ids()).collect()
    }
    pub(crate) fn destroy_hazard(&mut self, srv: &mut Server, net: u32) {
        match self.hazard(net).map(|h| h.0) {
            Some(HazardKind::Tantrum) => self.destroy_tantrum(srv, net, false),
            Some(HazardKind::AmnesticCloud) => self.destroy_cloud(net),
            Some(HazardKind::Sinkhole) => {
                self.hazards.map.forget_sinkhole(net);
                srv.destroy(net, self);
            }
            None => {}
        }
    }

    fn set_stained(&mut self, id: u32, duration: f32) {
        self.enable_hazard_effect(id, MovementEffect::Stained as usize, duration);
    }
    /// EnableEffect(duration): ServerSetState(max(intensity, 1), duration).
    fn enable_hazard_effect(&mut self, id: u32, index: usize, duration: f32) {
        let Some(current) = self.get::<PlayerEffectsController>(id, 2) else {
            return;
        };
        let intensity = current.values[index].max(1);
        self.edit::<PlayerEffectsController>(id, 2, 1)
            .timed_state(index, intensity, duration);
    }

    fn hazard_ignores(&self, id: u32) -> bool {
        self.current_role(id).is_some_and(|r| r.role.team() == Team::Scps)
    }

    /// TantrumEnvironmentalHazard.OnExit after base removal.
    fn tantrum_exit(&mut self, net: u32, id: u32) {
        let Some(t) = self.hazards.tantrums.get_mut(&net) else {
            return;
        };
        t.affected.retain(|&v| v != id);
        if t.active() && !self.hazard_ignores(id) {
            self.set_stained(id, 2.);
        }
        self.tell_left_hazard(net, id);
    }
    /// Somebody is not in a hazard any more.
    pub(crate) fn tell_left_hazard(&mut self, net: u32, id: u32) {
        self.tell_later(|_| PlayerLeftHazard { player: Player(id), hazard: Hazard(net) });
    }

    /// TantrumEnvironmentalHazard.ServerDestroy.
    pub(crate) fn destroy_tantrum(&mut self, srv: &mut Server, net: u32, sizzle: bool) {
        let Some(t) = self.hazards.tantrums.get_mut(&net) else {
            return;
        };
        if t.destroyed {
            return;
        }
        t.sizzle |= sizzle;
        let affected = t.affected.clone();
        for id in affected.into_iter().rev() {
            self.tantrum_exit(net, id);
        }
        let t = self.hazards.tantrums.get_mut(&net).unwrap();
        t.destroyed = true;
        t.destroy_in = Some(DELAYED_DESTROY);
        let payload = [u8::from(t.sizzle)];
        srv.send_rpc(net, 0, function_hash(RPC_DESPAWN), &payload, RELIABLE, true);
    }

    /// ExplosionGrenade.OnExploded subscribers (ExplosionAlarmTrigger and
    /// TantrumEnvironmentalHazard.CheckExplosion).
    pub(crate) fn hazards_exploded(&mut self, srv: &mut Server, pos: [f32; 3]) {
        self.trigger_alarms(pos);
        let hits: Vec<u32> = self
            .hazards
            .tantrums
            .iter()
            .filter(|(_, t)| {
                let c: [f32; 3] = std::array::from_fn(|i| t.root[i] + [0.2, -1.15, 0.][i]);
                (pos[1] - c[1]).abs() <= EXPLOSION_HEIGHT
                    && (c[0] - pos[0]).powi(2) + (c[2] - pos[2]).powi(2)
                        <= EXPLODE_DISTANCE * EXPLODE_DISTANCE
            })
            .map(|(&n, _)| n)
            .collect();
        for net in hits {
            self.destroy_tantrum(srv, net, true);
        }
    }

    /// EnvironmentalHazard.OnRoleChanged.
    pub(crate) fn hazards_role_changed(&mut self, id: u32) {
        self.sinkholes_role_changed(id);
        let nets: Vec<u32> = self
            .hazards
            .tantrums
            .iter()
            .filter(|(_, t)| t.affected.contains(&id))
            .map(|(&n, _)| n)
            .collect();
        for net in nets {
            self.tantrum_exit(net, id);
        }
    }

    /// EnvironmentalHazard.Update / TemporaryHazard.Update for every hazard.
    pub(crate) fn update_hazards(&mut self, srv: &mut Server, ids: &[u32], dt: f32) {
        self.update_triggers(srv, ids, dt);
        self.update_map_hazards(srv, ids, dt);
        self.spawn_behind_phased_doors(ids);
        let nets: Vec<u32> = self.hazards.tantrums.keys().copied().collect();
        for net in nets {
            let t = &self.hazards.tantrums[&net];
            if let Some(left) = t.destroy_in {
                let left = left - dt;
                if left <= 0. {
                    self.hazards.tantrums.remove(&net);
                    srv.destroy(net, self);
                } else {
                    self.hazards.tantrums.get_mut(&net).unwrap().destroy_in = Some(left);
                }
                continue;
            }
            let (source, max_distance) = (t.source(), t.max_distance);
            for &id in ids {
                if !self.movement.active(id) {
                    continue;
                }
                let Some(pos) = srv.identity(id).map(|i| i.position) else {
                    continue;
                };
                let affected = self.hazards.tantrums[&net].affected.contains(&id);
                if in_area(source, pos, max_distance, MAX_HEIGHT_DISTANCE) {
                    if affected {
                        // OnStay.
                        self.set_stained(id, 1.);
                    } else if self.hazards.tantrums[&net].active() && !self.hazard_ignores(id) {
                        // OnEnter.
                        let (player, hazard) = (Player(id), Hazard(net));
                        if allowed!(self, srv, PlayerEnteringHazard { player, hazard }) {
                            self.hazards.tantrums.get_mut(&net).unwrap().affected.push(id);
                            self.set_stained(id, 1.);
                            tell!(self, srv, PlayerEnteredHazard { player, hazard });
                        }
                    }
                } else if affected {
                    self.tantrum_exit(net, id);
                }
            }
            // TemporaryHazard.Update with TantrumEnvironmentalHazard.DecaySpeed.
            let speed = 1. + self.scp244_fog_at(source);
            let t = self.hazards.tantrums.get_mut(&net).unwrap();
            if t.active() {
                if t.elapsed > HAZARD_DURATION {
                    self.destroy_tantrum(srv, net, false);
                } else {
                    t.elapsed += dt * speed;
                }
            }
        }
    }

    /// Scp173TantrumAbility.CheckDeath: Hume Shield reward for stained kills.
    pub(crate) fn tantrum_kill_reward(&mut self, srv: &mut Server, victim: u32, attacker: u32) {
        if !self
            .current_role(attacker)
            .is_some_and(|r| r.role == Role::Scp173)
            || self
                .get::<PlayerEffectsController>(victim, 2)
                .is_none_or(|e| e.values[MovementEffect::Stained as usize] == 0)
        {
            return;
        }
        let flamingo = self.current_role(victim).is_some_and(|r| {
            matches!(
                r.role,
                Role::Flamingo | Role::AlphaFlamingo | Role::NtfFlamingo | Role::ChaosFlamingo
            )
        });
        let reward = if flamingo { 100. } else { 400. };
        let Some(stats) = self.stats(attacker) else {
            return;
        };
        let value = (stats.cur(crate::stats::StatId::HumeShield) + reward)
            .min(stats.max(crate::stats::StatId::HumeShield));
        self.set_hume(srv, attacker, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[test]
    fn area_is_a_cylinder() {
        assert!(in_area([0.; 3], [2., 0.55, 0.], 2., 0.55));
        assert!(!in_area([0.; 3], [2., 0.56, 0.], 2., 0.55));
        assert!(!in_area([0.; 3], [1.5, 0., 1.5], 2., 0.55));
    }

    #[tokio::test]
    async fn tantrum_stains_humans_and_despawns_after_duration() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::ClassD);
        l.set_role(b, Role::Scp173);
        let pos = l.server.identity(a).unwrap().position;
        let root = [pos[0] - 0.2, pos[1] + 0.3, pos[2]];
        let net = l.world.spawn_tantrum(&mut l.server, root).unwrap();
        let ids = l.world.hub_ids();
        l.world.update_hazards(&mut l.server, &ids, 0.1);
        let stained = |l: &Lobby, id| {
            l.world.get::<PlayerEffectsController>(id, 2).unwrap().values
                [MovementEffect::Stained as usize]
        };
        assert_eq!(stained(&l, a), 1);
        assert_eq!(stained(&l, b), 0);
        assert_eq!(l.world.hazards.tantrums[&net].affected, [a]);
        l.world.hazards.tantrums.get_mut(&net).unwrap().elapsed = 181.;
        l.world.update_hazards(&mut l.server, &ids, 0.1);
        assert!(l.world.hazards.tantrums[&net].destroyed);
        assert!(l.world.hazards.tantrums[&net].affected.is_empty());
        l.world.update_hazards(&mut l.server, &ids, 6.);
        assert!(!l.world.hazards.tantrums.contains_key(&net));
        assert!(l.server.identity(net).is_none());
    }
}
