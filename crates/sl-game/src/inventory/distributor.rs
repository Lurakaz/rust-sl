//! ItemDistributor: map item spawnpoints, distributor scenarios and the
//! pickups held back until their trigger door opens.
use crate::HashMap;
use super::{pickups::Info, template, ItemType, World};
use crate::layout::{scenarios, ItemSpawnpoint, LocalPose};
use sl_core::Server;
use sl_plugin::api::Pickup;

/// A pickup created by ServerCreatePickup and registered to a door.
pub(crate) struct Unspawned {
    kind: ItemType,
    position: [f32; 3],
    rotation: [f32; 4],
    /// The ServerCreatePickup serial of a firearm, holding its distributed state.
    created: Option<u16>,
}

#[derive(Default)]
pub(crate) struct Distributor {
    /// SpawnablesDistributorBase._unspawnedObjects by door index.
    unspawned: HashMap<usize, Vec<Unspawned>>,
    /// Doors opened or destroyed since the last update (DoorEvents.OnDoorAction).
    pub(crate) opened: Vec<usize>,
}

fn world_pose(local: LocalPose, room: [f32; 3], yaw: f32) -> ([f32; 3], [f32; 4]) {
    let ([x, y, z], [qx, qy, qz, qw]) = local;
    let (s, c) = yaw.to_radians().sin_cos();
    let position = [room[0] + x * c + z * s, room[1] + y, room[2] + z * c - x * s];
    let (hs, hc) = (yaw.to_radians() * 0.5).sin_cos();
    // Quaternion product (0, hs, 0, hc) * local.
    let rotation = [
        hc * qx + hs * qz,
        hc * qy + hs * qw,
        hc * qz - hs * qx,
        hc * qw - hs * qy,
    ];
    (position, rotation)
}

/// GetRandomItemPreset: Random.Range(0, TotalWeight) against the running sum.
fn weighted<T>(items: &[T], chance: impl Fn(&T) -> f32) -> Option<&T> {
    if items.is_empty() {
        return None;
    }
    let total: f32 = items.iter().map(&chance).sum();
    let roll = crate::unity_random::stream().float(0., total);
    let mut sum = 0.;
    items.iter().find(|item| {
        sum += chance(item);
        roll <= sum
    })
}

impl World {
    /// ItemDistributor.PlaceSpawnables.
    pub(crate) fn distribute_items(&mut self, srv: &mut Server) {
        self.inventory.distributor = Distributor::default();
        let spawnpoints = self.layout.item_spawnpoints();
        // DistributorScenario.SelectProcessors, processors in Awake order.
        let mut selected = vec![false; spawnpoints.len()];
        for (id, scenario) in scenarios().iter().enumerate() {
            let mut list: Vec<usize> = (0..spawnpoints.len())
                .filter(|&i| {
                    spawnpoints[i].0.scenario == Some(id) && spawnpoints[i].0.kind != "RandomItemGroup"
                })
                .collect();
            if list.is_empty() {
                continue;
            }
            let max = (list.len() as f32).min(scenario.max);
            let roll = crate::unity_random::stream().float(scenario.min, max);
            let count = roll.round_ties_even() as i32;
            for _ in 0..count {
                if list.is_empty() {
                    break;
                }
                let pick = crate::unity_random::stream().index(list.len());
                selected[list.remove(pick)] = true;
            }
        }
        for (i, &(point, room, yaw)) in spawnpoints.iter().enumerate() {
            if point.empty >= crate::unity_random::stream().int(1, 101) {
                continue;
            }
            self.generate_spawnpoint(srv, point, selected[i], room, yaw);
        }
    }

    fn generate_spawnpoint(
        &mut self,
        srv: &mut Server,
        point: &'static ItemSpawnpoint,
        selected: bool,
        room: [f32; 3],
        yaw: f32,
    ) {
        let unselected = point.scenario.is_some() && !selected;
        let blacklist = point
            .scenario
            .map(|s| scenarios()[s].blacklist.as_slice())
            .filter(|b| !b.is_empty());
        match point.kind.as_str() {
            "RandomItemGroup" => {
                let Some((_, items)) = weighted(&point.groups, |g| g.0) else {
                    return;
                };
                for &(kind, pose) in items {
                    if let (Some(kind), Some(pose)) = (ItemType::from_i32(kind), pose) {
                        let (position, rotation) = world_pose(pose, room, yaw);
                        self.create_map_pickup(srv, kind, position, rotation, point.door.as_deref(), None);
                    }
                }
            }
            kind => {
                let preset = if kind == "Random" {
                    let preset = weighted(&point.presets, |p| p.1);
                    if unselected {
                        return;
                    }
                    preset
                } else {
                    if unselected {
                        return;
                    }
                    point.presets.first()
                };
                let Some((item, _, poses)) = preset else {
                    return;
                };
                if poses.is_empty() {
                    return;
                }
                let pose = poses[crate::unity_random::stream().index(poses.len())];
                let (Some(item), Some(pose)) = (ItemType::from_i32(*item), pose) else {
                    return;
                };
                let (position, rotation) = world_pose(pose, room, yaw);
                let blacklist = blacklist.filter(|_| kind == "Predefined");
                self.create_map_pickup(srv, item, position, rotation, point.door.as_deref(), blacklist);
            }
        }
    }

    /// ServerCreatePickup draws a serial for the instantiated pickup, then
    /// ServerRegisterPickup runs OnDistributed and SpawnPickup (or defers it
    /// to the trigger door), which draws the final serial.
    fn create_map_pickup(
        &mut self,
        srv: &mut Server,
        kind: ItemType,
        position: [f32; 3],
        rotation: [f32; 4],
        door: Option<&str>,
        blacklist: Option<&[i32]>,
    ) {
        let Some(asked) = ask!(self, srv, ItemSpawning { kind, position: position.into() }) else {
            return;
        };
        let kind = asked.kind;
        let Some(t) = template(kind) else {
            return;
        };
        if t.pickup.is_none() {
            return;
        }
        let created = self.inventory.next_serial();
        let firearm = t.firearm.is_some();
        if firearm {
            // SpawnPickup gives the pickup another serial, which loses this state
            // in the C#. It moves along here so map guns keep their attachments.
            self.distribute_firearm(srv, created, kind, blacklist);
        }
        let pending = Unspawned { kind, position, rotation, created: firearm.then_some(created) };
        match door.and_then(|name| self.doors.named(name)) {
            Some(door) => self.inventory.distributor.unspawned.entry(door).or_default().push(pending),
            None => self.spawn_map_pickup(srv, pending),
        }
    }

    /// ItemDistributor.SpawnPickup.
    fn spawn_map_pickup(&mut self, srv: &mut Server, pending: Unspawned) {
        let Some(t) = template(pending.kind) else {
            return;
        };
        let serial = self.inventory.next_serial();
        if let Some(created) = pending.created {
            self.inventory.guns.rekey(created, serial);
        }
        let info = Info { kind: pending.kind, serial, weight: t.weight, flags: 0 };
        // Nothing reads InitiallySpawnedItems.
        if let Some(net) = self.spawn_pickup(srv, info, pending.position, pending.rotation, |_| {}) {
            tell!(self, srv, ItemSpawned { pickup: Pickup(net), kind: pending.kind });
        }
    }

    /// SpawnablesDistributorBase.SpawnForDoor for the doors opened or destroyed
    /// since the last call.
    /// Scp079CurrentCameraSync.SetCurrentCamera queues its room's doors here too.
    pub(crate) fn spawn_for_opened_doors(&mut self, srv: &mut Server) {
        let opened = std::mem::take(&mut self.inventory.distributor.opened);
        for door in opened {
            self.spawn_structures_for_door(srv, door);
            for pending in self.inventory.distributor.unspawned.remove(&door).unwrap_or_default() {
                self.spawn_map_pickup(srv, pending);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    #[test]
    fn yaw_rotates_positions_and_rotations_like_unity() {
        let (p, q) = world_pose(([1., 2., 0.], [0., 0., 0., 1.]), [10., 0., 0.], 90.);
        assert!((p[0] - 10.).abs() < 1e-5 && (p[1] - 2.).abs() < 1e-5 && (p[2] + 1.).abs() < 1e-5);
        let half = std::f32::consts::FRAC_1_SQRT_2;
        assert!((q[1] - half).abs() < 1e-5 && (q[3] - half).abs() < 1e-5);
    }

    #[tokio::test]
    async fn generation_spawns_map_items_and_holds_door_items_back() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        l.world.place_spawnables(&mut l.server);
        let spawned = l.world.inventory.pickups.bodies.len();
        assert!(spawned > 50, "{spawned}");
        let held: usize = l.world.inventory.distributor.unspawned.values().map(Vec::len).sum();
        assert!(held > 0);
        // Every map pickup falls onto the furniture or floor below its
        // spawnpoint and comes to rest there. LCZ_Plants places its keycard
        // 1.59 m above the floor.
        // Scp244Spawner's outdated HczWarhead position drops its jar from
        // 301 m, 200 m above any floor, so that one is left out.
        let start: Vec<_> = l.world.inventory.pickups.bodies.iter()
            .map(|(&n, b)| (n, b.position))
            .filter(|(_, p)| (p.y - 301.).abs() > 0.01)
            .collect();
        l.world.layout.expire_structures();
        l.world.update_structures(&mut l.server);
        for _ in 0..500 {
            l.world.update_pickups(&mut l.server, 0.02);
        }
        for (net, from) in start {
            let body = &l.world.inventory.pickups.bodies[&net];
            assert!(body.sleeping && (body.position - from).norm() < 1.7, "{from:?} {body:?}");
        }
        // Opening a trigger door spawns its pickups with fresh serials.
        let door = *l.world.inventory.distributor.unspawned.keys().next().unwrap();
        let count = l.world.inventory.distributor.unspawned[&door].len();
        l.world.inventory.distributor.opened.push(door);
        l.world.spawn_for_opened_doors(&mut l.server);
        assert_eq!(l.world.inventory.pickups.bodies.len(), spawned + count);
        // Map firearms are loaded and carry their random attachments.
        let guns = l.world.inventory.guns.by_serial.values().filter(|g| g.mag > 1).count();
        assert!(guns > 0);
    }
}
