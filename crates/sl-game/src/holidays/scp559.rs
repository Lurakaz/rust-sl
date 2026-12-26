//! Scp559Cake: the birthday cake that shrinks whoever eats a slice.
use crate::{inventory::effects::index::SCP559, layout::geometry::pose, state::Scp559Cake, world::Component, World};
use rapier3d::{
    na::Point3,
    prelude::{ColliderHandle, SharedShape, Vector},
};
use sl_core::{Identity, Server};

const ASSET: u32 = 689741320;
/// _maxSlices, _spawnedDuration, _respawnTime, _cakeRadius and _dissolveSpeed.
const MAX_SLICES: u8 = 10;
const SPAWNED_DURATION: f32 = 120.;
const RESPAWN_TIME: f32 = 30.;
const CAKE_RADIUS: f32 = 0.35;
const DISSOLVE_SPEED: f32 = 2.;
/// Scp559Spawnpoint.PedestalHeight.
const PEDESTAL_HEIGHT: f32 = 1.042;
/// The InteractableCollider of the prefab, relative to its root.
const COLLIDER: [f32; 3] = [0.0001, 1.0233, -0.5425];
/// The pedestal and cake MeshColliders, solids of revolution, as slices from
/// one height and radius to the next.
const SOLIDS: [[f32; 4]; 5] = [
    [-0.0035, 0.2155, 0.0527, 0.169],
    [0.0527, 0.169, 0.2015, 0.102],
    [0.2015, 0.102, 1.0262, 0.097],
    [1.0262, 0.348, 1.0586, 0.348],
    [1.0586, 0.2875, 1.1698, 0.25],
];

pub(super) struct Cake {
    net: u32,
    remaining: f32,
    /// _fade: the visuals and colliders last until it is over.
    fade: f32,
    solids: Vec<ColliderHandle>,
}

fn solids() -> impl Iterator<Item = SharedShape> {
    const SIDES: usize = 24;
    SOLIDS.into_iter().filter_map(|[low, wide, high, narrow]| {
        let ring = |y: f32, radius: f32| {
            (0..SIDES).map(move |i| {
                let (sin, cos) = (i as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
                Point3::new(cos * radius, y, sin * radius)
            })
        };
        let points: Vec<_> = ring(low, wide).chain(ring(high, narrow)).collect();
        SharedShape::convex_hull(&points)
    })
}

impl World {
    pub(super) fn spawn_cake(&mut self, srv: &mut Server) {
        let Some((meta, _)) = crate::death::prefab_meta(ASSET) else {
            return;
        };
        self.layout.pending = Some(vec![Component::new(Scp559Cake::default())]);
        let net = srv.spawn(Identity::new(ASSET, 0, meta).named("SCP-559 Cake(Clone)"), None, self);
        self.holidays.cake = Some(Cake { net, remaining: 0., fade: 0., solids: Vec::new() });
    }

    /// Scp559Cake.UpdateServer, and the _visuals of UpdateVisual.
    pub(crate) fn update_cake(&mut self, srv: &mut Server, dt: f32) {
        let Some(cake) = self.holidays.cake.as_mut() else {
            return;
        };
        let net = cake.net;
        cake.remaining -= dt;
        let over = cake.remaining <= 0.;
        let spawned = self.get::<Scp559Cake>(net, 0).is_some_and(|c| c.spawned);
        if over && spawned {
            self.edit::<Scp559Cake>(net, 0, 2).spawned = false;
            self.holidays.cake.as_mut().unwrap().remaining = RESPAWN_TIME;
        } else if over && self.round_started() && self.round_length(srv) >= f64::from(RESPAWN_TIME) {
            if let Some((position, pedestal)) = self.cake_spawnpoint(srv) {
                *self.edit::<Scp559Cake>(net, 0, 15) = Scp559Cake { slices: MAX_SLICES, spawned: true, pedestal, position };
                if let Some(identity) = srv.identity_mut(net) {
                    identity.position = position;
                }
                let cake = self.holidays.cake.as_mut().unwrap();
                cake.remaining = SPAWNED_DURATION;
                self.layout.scene.remove(&std::mem::take(&mut cake.solids));
                let at = pose(position, [0., 0., 0., 1.]);
                cake.solids = self.layout.scene.insert_shapes(solids().map(|s| (at, s, 0)), true);
            }
        }
        let spawned = self.get::<Scp559Cake>(net, 0).is_some_and(|c| c.spawned);
        let cake = self.holidays.cake.as_mut().unwrap();
        cake.fade = (cake.fade + if spawned { dt } else { -dt } * DISSOLVE_SPEED).clamp(0., 1.);
        if cake.fade <= 0. && !cake.solids.is_empty() {
            self.layout.scene.remove(&std::mem::take(&mut cake.solids));
        }
    }

    /// Scp559Cake.TryGetSpawnPoint: a free spawnpoint of the rooms with most
    /// humans who had no cake yet.
    fn cake_spawnpoint(&self, srv: &Server) -> Option<([f32; 3], bool)> {
        let mut rooms: Vec<(usize, u32)> = Vec::new();
        let mut most = 0;
        for id in self.hub_ids() {
            if !self.current_role(id).is_some_and(|r| r.role.is_human()) {
                continue;
            }
            let room = srv.identity(id).and_then(|i| self.layout.room_at(i.position));
            let Some(room) = room.filter(|&r| self.layout.cake_spawnpoint(r).is_some()) else {
                continue;
            };
            let hungry = u32::from(self.effect(id, SCP559) == 0);
            let count = match rooms.iter_mut().find(|r| r.0 == room) {
                Some(known) => {
                    known.1 += hungry;
                    known.1
                }
                None => {
                    rooms.push((room, hungry));
                    hungry
                }
            };
            most = most.max(count);
        }
        // No layer is called "Pickup" in this build, so only hitboxes matter.
        let taken = |at: [f32; 3]| {
            self.hub_ids().into_iter().any(|id| {
                let body = srv.identity(id).and_then(|i| self.hitboxes(id, i.position.into()));
                body.is_some_and(|b| !b.overlap_sphere(at.into(), CAKE_RADIUS).is_empty())
            })
        };
        let points: Vec<_> = rooms
            .into_iter()
            .filter(|r| r.1 >= most)
            .filter_map(|r| self.layout.cake_spawnpoint(r.0))
            .filter(|p| !taken(p.0))
            .collect();
        if points.is_empty() {
            return None;
        }
        let (mut position, hidden) = points[crate::unity_random::stream().index(points.len())];
        if hidden {
            position[1] -= PEDESTAL_HEIGHT;
        }
        Some((position, !hidden))
    }

    /// Scp559Cake.ServerInteract.
    pub(crate) fn interact_cake(&mut self, srv: &mut Server, player: u32, net: u32, _collider: u8) -> bool {
        if self.holidays.cake.as_ref().is_none_or(|c| c.net != net) {
            return false;
        }
        let Some(cake) = self.get::<Scp559Cake>(net, 0) else {
            return true;
        };
        let (edible, slices) = (cake.spawned && cake.slices != 0, cake.slices);
        let point = Vector::from(cake.position) + Vector::from(COLLIDER);
        if edible
            && self.verify_facility_interaction(srv, player, point.into())
            && self.current_role(player).is_some_and(|r| r.role.is_human())
            && self.effect(player, SCP559) == 0
        {
            self.edit::<Scp559Cake>(net, 0, 1).slices = slices - 1;
            self.server_set_effect(player, SCP559, 1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory::ItemType, roles::RoleTypeId as Role, test_support::Lobby};

    /// A started round on a map with the cake, everyone Class-D in one room.
    async fn party(count: usize) -> (Lobby, u32, usize) {
        let mut l = Lobby::christmas(count, 53845).await;
        let room = (0..l.world.layout.room_count()).find(|&r| l.world.layout.cake_spawnpoint(r).is_some_and(|c| !c.1)).unwrap();
        let mut at = l.world.layout.cake_spawnpoint(room).unwrap().0;
        at[0] += 1.;
        assert_eq!(l.world.layout.room_at(at), Some(room));
        for id in l.players.clone() {
            l.set_role(id, Role::ClassD);
            l.server.identity_mut(id).unwrap().position = at;
        }
        l.world.force_round_start(&mut l.server);
        let net = l.world.holidays.cake.as_ref().unwrap().net;
        (l, net, room)
    }
    fn start(l: &mut Lobby, seconds: f64) {
        let lobby = l.world.lobby.as_ref().unwrap().net_id;
        let now = l.server.local_time();
        l.world.edit::<crate::state::RoundStart>(lobby, 0, 0).timestamp = now - seconds;
    }

    #[tokio::test]
    async fn cake_appears_feeds_and_leaves() {
        let (mut l, net, room) = party(2).await;
        let (a, b) = (l.players[0], l.players[1]);
        let cake = |l: &Lobby| {
            let c = l.world.get::<Scp559Cake>(net, 0).unwrap();
            (c.spawned, c.slices, c.pedestal, c.position)
        };
        start(&mut l, 20.);
        l.world.update_cake(&mut l.server, 0.1);
        assert!(!cake(&l).0);
        start(&mut l, 31.);
        // Somebody stands on the spot.
        let spot = l.world.layout.cake_spawnpoint(room).unwrap().0;
        let beside = l.server.identity(a).unwrap().position;
        l.server.identity_mut(a).unwrap().position = spot;
        l.world.update_cake(&mut l.server, 0.1);
        assert!(!cake(&l).0);
        l.server.identity_mut(a).unwrap().position = beside;
        l.world.update_cake(&mut l.server, 0.1);
        assert_eq!(cake(&l), (true, 10, true, spot));
        assert!(l.world.layout.scene.check_sphere([spot[0], spot[1] + 1., spot[2]], 0.05));

        assert!(l.world.interact_cake(&mut l.server, a, net, 0));
        assert_eq!((cake(&l).1, l.world.effect(a, SCP559)), (9, 1));
        // One slice each, humans only and within reach.
        l.world.interact_cake(&mut l.server, a, net, 0);
        l.set_role(b, Role::Scp173);
        l.server.identity_mut(b).unwrap().position = beside;
        l.world.interact_cake(&mut l.server, b, net, 0);
        assert_eq!((cake(&l).1, l.world.effect(b, SCP559)), (9, 0));
        assert!(!l.world.interact_cake(&mut l.server, a, a, 0));

        l.world.update_cake(&mut l.server, 120.);
        assert!(!cake(&l).0);
        assert!(!l.world.layout.scene.check_sphere([spot[0], spot[1] + 1., spot[2]], 0.05));
        l.world.update_cake(&mut l.server, 29.);
        assert!(!cake(&l).0);
        l.world.update_cake(&mut l.server, 1.1);
        assert!(cake(&l).0);
    }

    #[tokio::test]
    async fn slices_shrink_the_eater_until_scp500() {
        let (mut l, ..) = party(1).await;
        let a = l.players[0];
        let feet = |l: &Lobby| {
            let body = l.world.hitboxes(a, Vector::zeros()).unwrap();
            let centers: Vec<f32> = (0..body.count()).map(|i| body.center(i).y).collect();
            (centers.iter().copied().fold(f32::MAX, f32::min), centers.iter().copied().fold(f32::MIN, f32::max))
        };
        let (low, high) = feet(&l);
        l.world.server_set_effect(a, SCP559, 1);
        l.world.update_item_effects(&mut l.server, 1.);
        assert!((l.world.cake_scale(a) - (1. - 0.25 * 0.18)).abs() < 1e-4);
        l.world.update_item_effects(&mut l.server, 10.);
        assert!((l.world.cake_scale(a) - 0.75).abs() < 1e-6);
        let (small_low, small_high) = feet(&l);
        // The model shrinks towards its feet, 0.97 m under the hub.
        assert!((small_low - (low * 0.75 - 0.97 * 0.25)).abs() < 1e-3);
        assert!((small_high - (high * 0.75 - 0.97 * 0.25)).abs() < 1e-3);
        for (param, value) in [(20, -0.2), (10, -0.3), (5, 0.1)] {
            assert!((l.world.weapon_effects(a, param) - value).abs() < 1e-6);
        }
        l.world.use_medical_item(a, ItemType::SCP500);
        assert_eq!(l.world.effect(a, SCP559), 0);
        l.world.update_item_effects(&mut l.server, 10.);
        assert_eq!(l.world.cake_scale(a), 1.);
    }
}
