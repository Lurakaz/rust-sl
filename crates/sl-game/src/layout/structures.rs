//! StructureDistributor and its queue of structures waiting on named doors.
use crate::HashMap;
use super::{geometry, tables, Layout, Registration, Spawn, Template, UnityRandom, Vec3, World};
use crate::templates::{evaluate, Curve};
use serde::Deserialize;
use sl_core::Server;

#[derive(Deserialize)]
pub(super) struct Point(Vec3, [f32; 4], Vec<u8>, String);

#[derive(Deserialize)]
pub(super) struct Settings {
    delay: f32,
    /// UnfreezeDelay.
    unfreeze: f32,
    templates: Vec<Structure>,
}

#[derive(Deserialize)]
struct Structure {
    asset: u32,
    kind: u8,
    curve: Curve,
    template: Template,
}

#[derive(Default)]
pub(super) struct Distributor {
    pub(super) started: f64,
    placed: bool,
    unfrozen: bool,
    unspawned: HashMap<usize, Vec<Spawn>>,
}

impl Settings {
    /// Draw every curve first. Guaranteed instances keep the prefab order.
    /// The remaining ones are removed at random, preserving the other indices.
    fn queue(&self, rng: &mut UnityRandom<impl crate::unity_random::Source>) -> Vec<usize> {
        let mut queue = Vec::new();
        let mut optional = Vec::new();
        for (i, template) in self.templates.iter().enumerate() {
            let count = evaluate(&template.curve, rng.float(0., 1.)).floor() as usize;
            let required = evaluate(&template.curve, 0.).floor() as usize;
            for j in 0..count {
                if j < required {
                    queue.push(i);
                } else {
                    optional.push(i);
                }
            }
        }
        while !optional.is_empty() {
            queue.push(optional.remove(rng.index(optional.len())));
        }
        queue
    }

    fn place(&'static self, layout: &Layout, rng: &mut UnityRandom<impl crate::unity_random::Source>) -> Vec<(&'static str, Spawn)> {
        let mut points = Vec::new();
        for room in &layout.rooms {
            let pose = room.pose();
            points.extend(room.room.structures.iter().map(|p| (pose, p)));
        }
        let mut compatible = Vec::new();
        let mut placements = Vec::new();
        for index in self.queue(rng) {
            let template = &self.templates[index];
            compatible.clear();
            for (i, (_, point)) in points.iter().enumerate() {
                if point.2.contains(&template.kind) {
                    compatible.push(i);
                }
            }
            if compatible.is_empty() {
                continue;
            }
            let (room, point) = points.remove(compatible[rng.index(compatible.len())]);
            let world = room * geometry::pose(point.0, point.1);
            let r = world.rotation;
            // Instantiate(prefab, tr.position, tr.rotation) replaces the root
            // transform, including the large editor offset of generators.
            placements.push((
                point.3.as_str(),
                Spawn {
                    doors: Vec::new(),
                    frames: Vec::new(),
                    room_pose: world,
                    walls: 0,
                    asset: template.asset,
                    template: &template.template,
                    scale: [1.; 3],
                    position: world.translation.vector.into(),
                    rotation: [r.i, r.j, r.k, r.w],
                },
            ));
        }
        placements
    }
}

impl World {
    /// SpawnablesDistributorBase.Update of the StructureDistributor and the
    /// ItemDistributor, which share their stopwatch and settings.
    pub(crate) fn update_structures(&mut self, srv: &mut Server) {
        if self.layout.structures.unfrozen || self.layout.rooms.is_empty() {
            return;
        }
        // An unscaled Stopwatch rather than the scaled delta passed to
        // movement and round logic.
        let settings = &tables().distributor;
        let elapsed = (srv.local_time() - self.layout.structures.started) as f32;
        if !self.layout.structures.placed {
            if elapsed > settings.delay {
                self.place_spawnables(srv);
            }
        } else if elapsed > settings.unfreeze {
            self.layout.structures.unfrozen = true;
            for body in self.inventory.pickups.bodies.values_mut().filter(|b| b.frozen) {
                body.frozen = false;
                body.wake();
            }
        }
    }

    /// PlaceSpawnables of both distributors.
    pub(crate) fn place_spawnables(&mut self, srv: &mut Server) {
        self.layout.structures.placed = true;
        let settings = &tables().distributor;
        let placements = settings.place(&self.layout, &mut crate::unity_random::stream());
        let mut registration = Registration::default();
        for (door, spawn) in placements {
            let handles = self.layout.scene.instantiate(spawn.asset, spawn.room_pose);
            for (component, part) in spawn.template.parts.iter().enumerate() {
                if part.locker.is_some() {
                    self.register_locker(0, component, &spawn);
                    self.inventory.lockers.solids(spawn.position, handles.clone());
                }
            }
            if !door.is_empty() {
                if let Some(id) = self.doors.named(door) {
                    self.layout
                        .structures
                        .unspawned
                        .entry(id)
                        .or_default()
                        .push(spawn);
                    continue;
                }
            }
            self.spawn_layout_identity(srv, &mut registration, &spawn);
        }
        self.distribute_items(srv);
        self.fill_lockers(srv);
        self.distribute_hazards(srv);
    }

    pub(crate) fn spawn_structures_for_door(&mut self, srv: &mut Server, door: usize) {
        let Some(pending) = self.layout.structures.unspawned.remove(&door) else {
            return;
        };
        let mut registration = Registration::default();
        for spawn in pending {
            self.spawn_layout_identity(srv, &mut registration, &spawn);
        }
    }
}
impl Layout {
    /// SpawnablesDistributorBase._unfrozen.
    pub(crate) fn unfrozen(&self) -> bool {
        self.structures.unfrozen
    }
    /// Runs the shared stopwatch past every delay.
    #[cfg(test)]
    pub(crate) fn expire_structures(&mut self) {
        self.structures.started -= 60.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::LockerState;
    use crate::test_support::Lobby;
    use crate::world::Behaviour;
    use sl_mirror::NetworkWriter;

    #[test]
    fn guarantee_order_and_generator_positions() {
        let settings = &tables().distributor;
        assert_eq!(settings.templates.len(), 25);
        let layout = Layout::generate(1);
        for seed in 1..=16 {
            let mut rng = UnityRandom::seed(seed);
            let queue = settings.queue(&mut rng);
            assert_eq!(&queue[..12], &[0, 1, 2, 3, 4, 5, 6, 6, 6, 7, 7, 7]);
            let placements = settings.place(&layout, &mut rng);
            let generators: Vec<_> = placements
                .iter()
                .filter(|(_, s)| s.template.parts[0].kind == "Scp079Generator")
                .map(|(_, s)| s.position)
                .collect();
            assert_eq!(generators.len(), 3);
            assert_ne!(generators[0], generators[1]);
            assert_ne!(generators[0], generators[2]);
            assert_ne!(generators[1], generators[2]);
            assert!(generators.iter().all(|p| p[1] < 100.));
        }
    }

    #[test]
    fn pedestal_drawer_has_a_second_weaver_mask() {
        let state = LockerState {
            opened: 4,
            drawer: Some(true),
        };
        let mut w = NetworkWriter::new();
        state.serialize(&mut w, true, 0).unwrap();
        assert_eq!(w.as_slice(), &[4, 0, 1]);
        let mut w = NetworkWriter::new();
        state.serialize(&mut w, false, 2).unwrap();
        assert_eq!(
            w.as_slice(),
            &[2, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1]
        );
    }

    #[tokio::test]
    async fn delay_and_opened_door_release_are_one_shot() {
        let mut l = Lobby::new(1, Default::default()).await;
        static STREAM: std::sync::LazyLock<std::sync::Mutex<UnityRandom>> =
            std::sync::LazyLock::new(|| std::sync::Mutex::new(UnityRandom::seed(1)));
        crate::unity_random::ROUND_STREAM.set(Some(&STREAM));
        l.world.generate_layout(&mut l.server, 1);
        l.world.layout.structures.started =
            l.server.local_time() - f64::from(tables().distributor.delay);
        l.world.update_structures(&mut l.server);
        assert!(!l.world.layout.structures.placed);
        l.world.layout.structures.started -= 0.001;
        l.world.update_structures(&mut l.server);
        assert!(l.world.layout.structures.placed);
        crate::unity_random::ROUND_STREAM.set(None);
        let pending = &l.world.layout.structures.unspawned;
        let door = *pending.keys().next().unwrap();
        l.world.inventory.distributor.opened.push(door);
        l.world.spawn_for_opened_doors(&mut l.server);
        assert!(!l.world.layout.structures.unspawned.contains_key(&door));
        l.world.layout.structures.started -= 30.;
        l.world.update_structures(&mut l.server);
        assert!(!l.world.layout.structures.unspawned.contains_key(&door));
    }
}
