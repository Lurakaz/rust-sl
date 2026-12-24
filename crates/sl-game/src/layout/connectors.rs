//! Resolve matching room exits before distributing the seeded connector queue.
use super::{distance2, tables, Placed, Random, Spawn, Template, Vec3};
use crate::unity_random::UnityRandom;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Connector {
    kind: u8,
    asset: u32,
    template: Template,
    minimum: usize,
    maximum: usize,
    low: f32,
    high: f32,
}
#[derive(Deserialize, Clone)]
pub(super) struct Socket {
    point: Vec3,
    rotation: [f32; 4],
    priority: i32,
    spawn: i32,
    advanced: bool,
    fallback: u8,
    choices: Vec<(u8, f32)>,
}
impl Socket {
    fn weight(&self, kind: u8) -> f32 {
        if self.advanced && !self.choices.iter().any(|v| v.1 > 0.) {
            return f32::from(kind != self.fallback);
        }
        self.choices
            .iter()
            .find(|v| v.0 == kind && v.1 > 0.)
            .map_or(0., |v| v.1)
    }
    fn merge(&mut self, other: &Self) {
        for (v, r) in self.point.iter_mut().zip(other.point) {
            *v = (*v + r) * 0.5;
        }
        self.choices.retain(|v| other.weight(v.0) > 0.);
        if !self.advanced && self.choices.is_empty() {
            self.choices.push((self.fallback, 1.));
        }
    }
    fn place(mut self, room: &Placed) -> Self {
        self.point = room.world(self.point);
        let (s, c) = (0.5 * room.yaw.to_radians()).sin_cos();
        let [x, y, z, w] = self.rotation;
        self.rotation = [c * x + s * z, c * y + s * w, c * z - s * x, c * w - s * y];
        self
    }
    fn spawn(self, c: &'static Connector) -> Spawn {
        Spawn {
            room_pose: super::geometry::Pose::identity(),
            doors: Vec::new(),
            frames: Vec::new(),
            walls: 0,
            asset: c.asset,
            template: &c.template,
            position: self.point,
            scale: [1.; 3],
            rotation: self.rotation,
        }
    }
}

fn resolve(rooms: &[Placed]) -> Vec<Socket> {
    // Mono HashSet enumerates slots in order and reuses the last removed slot.
    let mut slots: Vec<Option<Socket>> = Vec::new();
    let mut free = Vec::new();
    for room in rooms {
        for local in &room.room.sockets {
            let mut new = local.clone().place(room);
            let conflict = slots.iter().position(|s| {
                s.as_ref()
                    .is_some_and(|s| distance2(s.point, new.point) <= 1.)
            });
            if let Some(i) = conflict {
                let old = slots[i].as_mut().unwrap();
                if old.priority >= new.priority {
                    old.merge(&new);
                    continue;
                }
                new.merge(old);
            }
            if let Some(i) = free.pop() {
                slots[i] = Some(new);
            } else {
                slots.push(Some(new));
            }
            if let Some(i) = conflict {
                slots[i] = None;
                free.push(i);
            }
        }
    }
    slots.into_iter().flatten().collect()
}

pub(super) fn generate(rooms: &[Placed], seed: i32) -> Vec<Spawn> {
    distribute(rooms, seed, &mut crate::unity_random::stream())
}

fn distribute(rooms: &[Placed], seed: i32, unity: &mut UnityRandom<impl crate::unity_random::Source>) -> Vec<Spawn> {
    let mut sockets = resolve(rooms);
    let mut rng = Random::new(seed);
    let mut queue = Vec::new();
    let mut optional = Vec::new();
    for c in &tables().connectors {
        let count = sockets.iter().filter(|s| s.weight(c.kind) > 0.).count() as f32;
        let min = c.minimum.max((count * c.low).round_ties_even() as usize);
        let max = c.maximum.min((count * c.high).round_ties_even() as usize);
        queue.extend(std::iter::repeat_n(c, min));
        optional.extend(std::iter::repeat_n(c, max.saturating_sub(min)));
    }
    for i in (1..optional.len()).rev() {
        optional.swap(i, rng.index(i + 1));
    }
    let mut result = Vec::new();
    for c in queue.into_iter().chain(optional) {
        let Some(priority) = sockets
            .iter()
            .filter(|s| s.weight(c.kind) > 0.)
            .map(|s| s.spawn)
            .max()
        else {
            continue;
        };
        let mut eligible = sockets
            .iter()
            .enumerate()
            .filter(|(_, s)| s.spawn == priority && s.weight(c.kind) > 0.);
        let total = eligible
            .clone()
            .map(|(_, s)| f64::from(s.weight(c.kind)))
            .sum::<f64>();
        let roll = rng.double() * total;
        let mut cutoff = 0.;
        let (i, _) = eligible
            .find(|(_, s)| {
                cutoff += f64::from(s.weight(c.kind));
                roll <= cutoff
            })
            .unwrap();
        result.push(sockets.remove(i).spawn(c));
    }
    for s in sockets {
        let kind = if s.advanced && !s.choices.is_empty() {
            s.choices[unity.index(s.choices.len())].0
        } else {
            s.fallback
        };
        if let Some(c) = tables().connectors.iter().find(|c| c.kind == kind) {
            result.push(s.spawn(c));
        }
    }
    result
}

#[test]
fn seed_27_advanced_fallback_uses_unity_stream() {
    let layout = super::Layout::generate(27);
    let ids = |state| {
        distribute(&layout.rooms, 27, &mut UnityRandom(state))
            .into_iter()
            .map(|s| s.asset)
            .collect::<Vec<_>>()
    };
    let a = ids([1, 2, 3, 4]);
    let b = ids([1, 2, 3, 5]);
    let changed: Vec<_> = a
        .iter()
        .zip(&b)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .collect();
    assert_eq!(changed, [(131, (&2295511789, &3999209566))]);
}
