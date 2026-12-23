//! NTF helicopter arrival, rope deployment and return of player control.
use super::{
    geometry::{pose, Pose},
    tables, Behaviour, SpawnPoint, Vec3, World,
};
use crate::{
    state::PlayerId,
    templates::{evaluate, Curve},
    unity_random, MovementEffect,
};
use rapier3d::prelude::{Point, Vector};
use serde::Deserialize;
use sl_core::{Server, RELIABLE};
use sl_mirror::{rpc::function_hash, NetworkWriter, Result, WireWrite};
use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};

type Rotation = rapier3d::na::UnitQuaternion<f32>;

const CLEANUP: &str = "System.Void PlayerRoles.FirstPersonControl.Spawnpoints.SpawnSequences.NtfHelicopter.HelicopterSequenceSpawner::RpcCleanupRemainingDummies()";
const DEPLOY: &str = "System.Void PlayerRoles.FirstPersonControl.Spawnpoints.SpawnSequences.NtfHelicopter.HelicopterSequenceSpawner::RpcDeployPlayerDummy(ReferenceHub,System.Byte,System.Byte)";

#[derive(Deserialize)]
pub(super) struct Prefab {
    waiting: Vec3,
    points: Vec<Vec3>,
    hover: Vec3,
    rotation: [f32; 4],
    flight: Flight,
    ropes: Vec<RopeData>,
    /// HelicopterCharacterDummy._rappelingReferencePose under the dummy.
    grab: Vec3,
    delay: [f32; 2],
    arrival: f32,
    deploy: f32,
    retract: f32,
    auto_return: f32,
    stages: [f32; 3],
    speed: f32,
    acceleration: f32,
    move_time: f32,
}

/// The arrival HelicopterAnimation and its HelicopterFlightPath.
#[derive(Deserialize)]
struct Flight {
    /// Position and forward of every waypoint.
    waypoints: Vec<[Vec3; 2]>,
    progress: Curve,
    banking: Curve,
    response: f32,
    tilt: f32,
    drag: f32,
}
/// HelicopterFlightPath.SamplesPerSegment.
const SAMPLES: usize = 32;
impl Flight {
    /// EvaluateParameter: position, heading in radians, and the first and
    /// second derivatives by the parameter.
    fn at(&self, parameter: f32) -> (Vector<f32>, f32, Vector<f32>, Vector<f32>) {
        let count = self.waypoints.len();
        let i = (parameter as usize).min(count - 2);
        let t = parameter - i as f32;
        let position = |i: usize| Vector::from(self.waypoints[i][0]);
        let yaw = |i: usize| self.waypoints[i][1][0].atan2(self.waypoints[i][1][2]);
        let turn = |a: f32, b: f32| (b - a + PI).rem_euclid(TAU) - PI;
        let (start, end) = (position(i), position(i + 1));
        let before = if i > 0 { position(i - 1) - start } else { start - end };
        let after = if i + 2 < count { position(i + 2) - start } else { (end - start) * 2. };
        let ahead = end - start;
        let (a, b, c, d) = (before + ahead, (ahead - before) * 3., (before + ahead) * 3., after - before - ahead * 3.);
        // The headings are unwrapped along the path.
        let ahead = turn(yaw(i), yaw(i + 1));
        let before = if i > 0 { -turn(yaw(i - 1), yaw(i)) } else { -ahead };
        let after = ahead + if i + 2 < count { turn(yaw(i + 1), yaw(i + 2)) } else { ahead };
        let (e, f, g, h) = (before + ahead, (ahead - before) * 3., (before + ahead) * 3., after - before - ahead * 3.);
        (
            start + (a + (b + (c + d * t) * t) * t) / 6.,
            yaw(i) + (e + t * (f + t * (g + t * h))) / 6.,
            (b + (c * 2. + d * 3. * t) * t) / 6.,
            (c * 2. + d * 6. * t) / 6.,
        )
    }
    /// HelicopterFlightPath.Rebuild: the distance at every sample.
    fn distances(&self) -> &'static [f32] {
        static DISTANCES: OnceLock<Vec<f32>> = OnceLock::new();
        DISTANCES.get_or_init(|| {
            let samples = (self.waypoints.len() - 1) * SAMPLES;
            let mut last = self.at(0.).0;
            let mut length = 0.;
            let step = |i| {
                let next = self.at(i as f32 / SAMPLES as f32).0;
                length += (next - std::mem::replace(&mut last, next)).norm();
                length
            };
            (0..=samples).map(step).collect()
        })
    }
    /// HelicopterAnimation.Evaluate. A dedicated server skips the HoverAnimation.
    fn pose(&self, elapsed: f32) -> Pose {
        let distances = self.distances();
        let length = distances[distances.len() - 1];
        let distance = (evaluate(&self.progress, elapsed) * length).clamp(0., length);
        let i = distances.partition_point(|&d| d <= distance).clamp(1, distances.len() - 1);
        let blend = (distance - distances[i - 1]) / (distances[i] - distances[i - 1]);
        let (position, yaw, first, second) = self.at(((i - 1) as f32 + blend) / SAMPLES as f32);
        let tangent = first.normalize();
        let curvature = (second - tangent * second.dot(&tangent)) / first.norm_squared();
        // EvaluateMotion.
        let time = elapsed.max(self.response);
        let [past, now, next] = [-1., 0., 1.].map(|k| evaluate(&self.progress, time + k * self.response));
        let change = (next - 2. * now + past) * length / (self.response * self.response);
        let speed = (next - past) * length / (2. * self.response) + change * (elapsed - time);
        let banking = evaluate(&self.banking, elapsed);
        let velocity = tangent * speed * banking;
        let acceleration = (tangent * change + curvature * speed * speed) * banking;
        let pull = acceleration + Vector::y() * 9.81 + velocity * self.drag;
        let up = match Rotation::rotation_between(&Vector::y(), &pull) {
            Some(q) => q.powf((self.tilt.to_radians() / q.angle().max(1e-6)).min(1.)) * Vector::y(),
            None => Vector::y(),
        };
        let forward = Vector::new(yaw.sin(), 0., yaw.cos());
        Pose::from_parts(position.into(), Rotation::face_towards(&(forward - up * forward.dot(&up)), &up))
    }
}

/// HelicopterRopeDeployer and HelicopterRopeAnimator, in helicopter space.
#[derive(Deserialize)]
struct RopeData {
    at: Vec3,
    forward: Vec3,
    length: f32,
    damping: f32,
    packed: f32,
    speed: f32,
    delay: f32,
}

const SEGMENTS: usize = 32;
const ITERATIONS: usize = 8;
const STEP: f32 = 0.02;

/// HelicopterVerletRope hanging from a helicopter that may still be gliding to
/// its last path point, in the space of the surface room.
struct Rope {
    anchor: Vector<f32>,
    nodes: [Vector<f32>; SEGMENTS + 1],
    previous: [Vector<f32>; SEGMENTS + 1],
    segment: f32,
    damping: f32,
}
impl Rope {
    /// HelicopterRopeAnimator.StartDeploy: ResetFoldedPose, then AddVelocity.
    fn eject(data: &RopeData, helicopter: &Pose) -> Self {
        let anchor = (helicopter * Point::from(data.at)).coords;
        let forward = helicopter.rotation * Vector::from(data.forward);
        let segment = data.length / SEGMENTS as f32;
        let down = data.packed / SEGMENTS as f32;
        let fold = Vector::new(forward.x, 0., forward.z).normalize() * (segment * segment - down * down).sqrt();
        let node = |i: usize| anchor - Vector::y() * (i as f32 * down) + fold * (i % 2) as f32;
        let nodes = std::array::from_fn(node);
        let push = |i| node(i) - if i == 0 { Vector::zeros() } else { forward * data.speed * STEP };
        Rope { anchor, nodes, previous: std::array::from_fn(push), segment, damping: data.damping }
    }

    /// FixedUpdate: Integrate, then SolveConstraints and SolveLongRangeConstraints.
    fn step(&mut self, anchor: Vector<f32>) {
        self.anchor = anchor;
        let drag = (-self.damping * STEP).exp();
        let gravity = Vector::new(0., -9.81 * STEP * STEP, 0.);
        (self.previous[0], self.nodes[0]) = (self.nodes[0], self.anchor);
        for (node, previous) in self.nodes.iter_mut().zip(&mut self.previous).skip(1) {
            let old = std::mem::replace(previous, *node);
            *node += (*node - old) * drag + gravity;
        }
        for _ in 0..ITERATIONS {
            for i in 0..SEGMENTS {
                let v = self.nodes[i + 1] - self.nodes[i];
                let length = v.norm();
                let excess = if length < 1e-5 {
                    let before = self.previous[i + 1] - self.previous[i];
                    v - before.try_normalize(1e-5).unwrap_or(-Vector::y()) * self.segment
                } else {
                    v * (1. - self.segment / length)
                };
                let share = if i == 0 { 1. } else { 0.5 };
                if i != 0 {
                    self.nodes[i] += excess * 0.5;
                }
                self.nodes[i + 1] -= excess * share;
            }
            for i in 1..=SEGMENTS {
                let (reach, v) = (self.segment * i as f32, self.nodes[i] - self.nodes[0]);
                if v.norm_squared() > reach * reach {
                    self.nodes[i] = self.nodes[0] + v * (reach / v.norm());
                }
            }
        }
    }

    fn sample(&self, distance: f32) -> Vector<f32> {
        let at = (distance / self.segment).clamp(0., SEGMENTS as f32);
        let i = (at as usize).min(SEGMENTS - 1);
        self.nodes[i].lerp(&self.nodes[i + 1], at - i as f32)
    }

    /// Where a HelicopterCharacterDummy ends its descent. The rope is longer
    /// than the way down, so its last node is under the ground and
    /// GetGroundPosition keeps it.
    fn landing(&self, spawnpoint: Vector<f32>) -> Vector<f32> {
        let end = self.nodes[SEGMENTS];
        let look = spawnpoint - end;
        let turn = rapier3d::na::UnitQuaternion::from_axis_angle(&Vector::y_axis(), look.x.atan2(look.z));
        let grab = turn * Vector::from(tables().helicopter.grab);
        let at = self.sample(self.anchor.y - end.y - grab.y);
        Vector::new(at.x - grab.x, end.y, at.z - grab.z)
    }
}

#[derive(Default)]
pub(super) struct Animator {
    sync_time: f64,
}
impl Behaviour for Animator {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        if !initial {
            w.write_u64(dirty);
        }
        if initial || dirty & 1 != 0 {
            w.write_f64(self.sync_time);
        }
        Ok(())
    }
}

pub(super) struct Sequence {
    net: u32,
    room: Pose,
    sync_time: f64,
    auto_return: bool,
    direction: i32,
    clock: usize,
    remaining: f32,
    unoccupied: Vec<usize>,
    riders: Vec<Rider>,
    ropes: Vec<Rope>,
    rope_time: f32,
    /// SpawnSequenceHandlerBase.CurrentFaction is set, and InvalidatedByWave.
    active: bool,
    invalidated: bool,
}

struct Rider {
    hub: u32,
    state: Stage,
    landing: Vec3,
    moved: bool,
    distance: f32,
    rope: usize,
    /// The landing spawnpoint in the surface room.
    point: Vec3,
}

enum Stage {
    Waiting,
    Jump(f32),
    Rappel(f32),
    Ground(f32),
    Restore(f32),
    Idle,
}

impl Sequence {
    pub(super) fn new(net: u32, room: Pose) -> Self {
        Self {
            net,
            room,
            sync_time: 0.,
            auto_return: false,
            direction: 0,
            clock: 0,
            remaining: 0.,
            unoccupied: Vec::new(),
            riders: Vec::new(),
            ropes: Vec::new(),
            rope_time: 0.,
            active: false,
            invalidated: false,
        }
    }

    /// OnStartSequence.
    fn start(&mut self) {
        self.direction = if unity_random::stream().value() > 0.5 { 1 } else { -1 };
        self.unoccupied = (0..tables().helicopter.points.len()).collect();
        self.remaining = 0.;
        self.clock = 0;
        self.active = true;
        self.invalidated = false;
    }

    /// The FixedUpdate of every HelicopterRopeDeployer while deployed.
    fn update_ropes(&mut self, now: f64, dt: f32) {
        let p = &tables().helicopter;
        if self.sync_time <= 0. || !self.deployed(now) {
            self.ropes.clear();
            self.rope_time = 0.;
            return;
        }
        let mut before = self.rope_time;
        self.rope_time += dt;
        if self.ropes.is_empty() {
            self.ropes = p.ropes.iter().map(|r| Rope::eject(r, &p.flight.pose(p.deploy + r.delay))).collect();
            before = 0.;
            self.rope_time = (now - self.sync_time) as f32 - p.deploy;
        }
        for (rope, data) in self.ropes.iter_mut().zip(&p.ropes) {
            let steps = |time: f32| ((time - data.delay).max(0.) / STEP) as usize;
            for i in steps(before)..steps(self.rope_time) {
                let helicopter = p.flight.pose(p.deploy + data.delay + (i + 1) as f32 * STEP);
                rope.step((helicopter * Point::from(data.at)).coords);
            }
        }
    }

    fn deployed(&self, now: f64) -> bool {
        let p = &tables().helicopter;
        if self.sync_time > 0. {
            now - self.sync_time > f64::from(p.deploy)
        } else {
            now + self.sync_time < f64::from(p.retract)
        }
    }

    fn world(&self, local: Vec3) -> Vec3 {
        (self.room * Point::from(local)).coords.into()
    }

    fn deploy(&mut self, srv: &mut Server, index: usize, player: i32) {
        let p = &tables().helicopter;
        self.remaining = unity_random::stream().float(p.delay[0], p.delay[1]);
        self.clock = (self.clock as i32 + self.direction).rem_euclid(p.ropes.len() as i32) as usize;
        if self.unoccupied.is_empty() {
            self.unoccupied.extend(0..p.points.len());
        }
        // NtfSpawnWave waits 14.1s, beyond the last arrival path key. The
        // dedicated server skips the client-side hover loop.
        let helicopter = pose(p.hover, p.rotation);
        let rope = helicopter * Point::from(p.ropes[self.clock].at);
        let right = helicopter.rotation * Vector::x();
        let (slot, _) = self
            .unoccupied
            .iter()
            .enumerate()
            .min_by(|(_, &a), (_, &b)| {
                let separation = |i: usize| (Point::from(p.points[i]) - rope).dot(&right).abs();
                separation(a).total_cmp(&separation(b))
            })
            .unwrap();
        let point = self.unoccupied.remove(slot);
        let landing = self.world(p.points[point]);
        let rider = &mut self.riders[index];
        rider.state = Stage::Jump(0.);
        rider.landing = landing;
        rider.rope = self.clock;
        rider.point = p.points[point];
        let mut w = NetworkWriter::new();
        PlayerId(player).write_to(&mut w).unwrap();
        w.write_u8(self.clock as u8);
        w.write_u8(point as u8);
        srv.send_rpc(
            self.net,
            1,
            function_hash(DEPLOY),
            w.as_slice(),
            RELIABLE,
            true,
        );
    }

    fn tick(&mut self, world: &mut World, srv: &mut Server, now: f64, dt: f32) {
        let p = &tables().helicopter;
        if self.auto_return
            && now - self.sync_time - f64::from(p.arrival) > f64::from(p.auto_return)
        {
            self.depart(world, now);
        }
        self.update_ropes(now, dt);
        if self.riders.is_empty() {
            return;
        }
        self.riders.retain(|rider| {
            !matches!(rider.state, Stage::Idle)
                && (!matches!(rider.state, Stage::Waiting) || world.player_id(rider.hub).is_some())
        });
        if self.riders.is_empty() {
            self.depart(world, now);
            return;
        }
        self.remaining = (self.remaining - dt).max(0.);
        if self.remaining == 0. {
            if let Some(i) = self
                .riders
                .iter()
                .rposition(|r| matches!(r.state, Stage::Waiting))
            {
                self.deploy(srv, i, world.player_id(self.riders[i].hub).unwrap());
            }
        }
        for r in &mut self.riders {
            let [jump, rappel, restore] = p.stages;
            r.state = match r.state {
                Stage::Jump(t) if t + dt >= jump => Stage::Rappel(0.),
                Stage::Jump(t) => Stage::Jump(t + dt),
                Stage::Rappel(t) if t + dt >= rappel => {
                    let point = Vector::from(r.point);
                    let landing = self.ropes.get(r.rope).map_or(point, |rope| rope.landing(point));
                    r.distance = (landing.x - point.x).hypot(landing.z - point.z);
                    Stage::Ground(0.)
                }
                Stage::Rappel(t) => Stage::Rappel(t + dt),
                Stage::Ground(speed) => {
                    let distance = r.distance;
                    if !r.moved && (distance / p.speed < p.move_time || distance <= 0.01) {
                        r.moved = true;
                        if let Some(role) = world.current_role(r.hub).map(|r| r.role) {
                            world.override_position(srv, r.hub, r.landing);
                            world.try_give_protection(srv, r.hub, role, None);
                        }
                    }
                    if !(0.01..=225.).contains(&distance) {
                        Stage::Restore(0.)
                    } else {
                        let target = p.speed.min((2. * p.acceleration * distance).sqrt());
                        let speed = speed
                            + (target - speed).clamp(-p.acceleration * dt, p.acceleration * dt);
                        r.distance = (distance - speed * dt).max(0.);
                        Stage::Ground(speed)
                    }
                }
                Stage::Restore(t) if t + dt >= restore => {
                    world.set_movement_effect(r.hub, MovementEffect::Rappelling, 0);
                    Stage::Idle
                }
                Stage::Restore(t) => Stage::Restore(t + dt),
                Stage::Idle | Stage::Waiting => continue,
            }
        }
    }

    fn depart(&mut self, world: &mut World, now: f64) {
        self.auto_return = false;
        if self.sync_time > 0. {
            self.sync_time = -now;
            world.edit::<Animator>(self.net, 0, 1).sync_time = self.sync_time;
        }
    }
}

impl World {
    /// NtfWaveAnimation.OnWaveTriggered, before the wave's 14.1s delay.
    pub fn start_ntf_arrival(&mut self, srv: &Server) {
        let Some(h) = &mut self.layout.helicopter else {
            return;
        };
        h.sync_time = srv.local_time();
        h.auto_return = true;
        let net = h.net;
        self.edit::<Animator>(net, 0, 1).sync_time = srv.local_time();
    }

    pub fn ntf_rope_deployed(&self, srv: &Server) -> bool {
        self.layout
            .helicopter
            .as_ref()
            .is_some_and(|h| h.deployed(srv.local_time()))
    }

    /// SpawnSequenceHandlerBase.OnWaveTriggered of an NTF miniwave.
    pub(super) fn invalidate_helicopter(&mut self) {
        if let Some(h) = self.layout.helicopter.as_mut() {
            h.invalidated |= h.active;
        }
    }

    /// ServerForceResetSpawnSequence before the next wave after a miniwave.
    fn reset_helicopter(&mut self, srv: &mut Server) {
        let Some(h) = self.layout.helicopter.as_mut().filter(|h| h.invalidated) else {
            return;
        };
        (h.active, h.invalidated, h.remaining) = (false, false, 0.);
        let points = &tables().helicopter.points;
        let riders: Vec<_> = std::mem::take(&mut h.riders)
            .iter()
            .map(|r| (r.hub, h.world(points[unity_random::stream().index(points.len())])))
            .collect();
        srv.send_rpc(h.net, 1, function_hash(CLEANUP), &[], RELIABLE, true);
        for (hub, position) in riders {
            self.override_position(srv, hub, position);
        }
    }

    pub(super) fn helicopter_spawn(&mut self, srv: &mut Server, now: f64, id: u32) -> Option<(Vec3, SpawnPoint)> {
        self.reset_helicopter(srv);
        let h = self.layout.helicopter.as_mut()?;
        let p = &tables().helicopter;
        let deployed = h.deployed(now);
        let mut rng = unity_random::stream();
        let position = h.world(if deployed {
            p.waiting
        } else {
            p.points[rng.index(p.points.len())]
        });
        drop(rng);
        if !h.active {
            h.start();
        }
        h.auto_return = false;
        if deployed {
            h.riders.push(Rider {
                hub: id,
                state: Stage::Waiting,
                landing: [0.; 3],
                moved: false,
                distance: 0.,
                rope: 0,
                point: [0.; 3],
            });
            self.set_movement_effect(id, MovementEffect::Rappelling, 1);
        }
        Some((position, self.layout.relative(position, 0.)?))
    }

    pub(crate) fn update_helicopter(&mut self, srv: &mut Server, dt: f32) {
        let Some(mut h) = self.layout.helicopter.take() else {
            return;
        };
        h.tick(self, srv, srv.local_time(), dt);
        self.layout.helicopter = Some(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        roles::{PlayerRoleManager, RoleTypeId as Role},
        test_support::Lobby,
    };

    #[test]
    fn animator_syncvar_and_deployment_hash() {
        assert_eq!(function_hash(DEPLOY), -564248498i32 as u16);
        assert_eq!(function_hash(CLEANUP), -1564390622i32 as u16);
        let a = Animator { sync_time: -15.5 };
        for initial in [true, false] {
            let mut w = NetworkWriter::new();
            a.serialize(&mut w, initial, 1).unwrap();
            let mut expected = Vec::new();
            if !initial {
                expected.extend(1u64.to_le_bytes());
            }
            expected.extend((-15.5f64).to_le_bytes());
            assert_eq!(w.as_slice(), expected);
        }
    }

    #[test]
    fn ropes_unfold_swing_and_come_to_rest_under_their_anchor() {
        let p = &tables().helicopter;
        let helicopter = pose(p.hover, p.rotation);
        for data in &p.ropes {
            let mut rope = Rope::eject(data, &helicopter);
            let side = |rope: &Rope| (rope.nodes[SEGMENTS] - rope.anchor).xz().norm();
            let mut swing = 0_f32;
            for _ in 0..200 {
                rope.step(rope.anchor);
                swing = swing.max(side(&rope));
            }
            assert!(swing > 0.5, "{swing}");
            assert!(rope.anchor.y - rope.nodes[SEGMENTS].y > data.length * 0.95);
            let gap = |rope: &Rope| {
                let point = Vector::from(p.points[0]);
                let landing = rope.landing(point);
                (landing - rope.sample(5.)).xz().norm()
            };
            assert!(gap(&rope) < 1.5);
            (0..2000).for_each(|_| rope.step(rope.anchor));
            assert!(side(&rope) < 0.01, "{}", side(&rope));
        }
    }

    #[test]
    fn the_helicopter_glides_and_levels_while_its_ropes_fall() {
        let p = &tables().helicopter;
        let hover = pose(p.hover, p.rotation);
        let gap = |t: f32| (p.flight.pose(t).translation.vector - hover.translation.vector).norm();
        assert!(gap(0.) > 100., "{}", gap(0.));
        assert!(gap(p.deploy) > 0.3 && gap(p.deploy) > gap(13.), "{}", gap(p.deploy));
        assert!(gap(p.arrival) < 1e-2, "{}", gap(p.arrival));
        let tilt = |t: f32| (p.flight.pose(t).rotation * Vector::y()).angle(&Vector::y()).to_degrees();
        assert!(tilt(p.deploy) > 0.5 && tilt(p.arrival) < 1e-2, "{} {}", tilt(p.deploy), tilt(p.arrival));
        assert!((0..150).all(|i| tilt(i as f32 / 10.) <= p.flight.tilt + 1e-3));
        // There is no hover loop on a dedicated server.
        assert!((p.flight.pose(16.).inv_mul(&hover)).translation.vector.norm() < 1e-3);
        assert!(p.flight.pose(16.).rotation.angle_to(&hover.rotation) < 1e-3);
        // The ropes keep their anchor on the moving helicopter.
        let mut h = Sequence::new(0, Pose::identity());
        h.sync_time = 1.;
        for i in 0..400 {
            h.update_ropes(13. + f64::from(i) / 100., 0.01);
        }
        for (rope, data) in h.ropes.iter().zip(&p.ropes) {
            assert!((rope.nodes[0] - (hover * Point::from(data.at)).coords).norm() < 1e-2);
        }
    }

    #[tokio::test]
    async fn a_miniwave_restarts_the_helicopter_sequence() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.world.generate_layout(&mut l.server, 1);
        l.world.layout.helicopter.as_mut().unwrap().sync_time = 10.;
        l.world.invalidate_helicopter();
        l.world.helicopter_spawn(&mut l.server, 24.1, a).unwrap();
        l.drain();
        l.world.helicopter_spawn(&mut l.server, 24.1, a).unwrap();
        let cleanup = |l: &mut Lobby| {
            let sent = l.outgoing(a, "Mirror.RpcMessage");
            sent.iter().filter(|m| m[7..9] == function_hash(CLEANUP).to_le_bytes()).count()
        };
        assert_eq!(cleanup(&mut l), 0);
        assert_eq!(l.world.layout.helicopter.as_ref().unwrap().riders.len(), 2);
        l.world.invalidate_helicopter();
        l.world.helicopter_spawn(&mut l.server, 24.1, a).unwrap();
        assert_eq!(cleanup(&mut l), 1);
        let h = l.world.layout.helicopter.as_ref().unwrap();
        assert!(h.riders.len() == 1 && h.active && !h.invalidated && h.unoccupied.len() == 14);
    }

    #[tokio::test]
    async fn ropes_deploy_last_registration_first_and_restore_control() {
        let mut l = Lobby::new(2, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let (a, b) = (l.players[0], l.players[1]);
        let prefab = &tables().helicopter;
        assert_eq!((prefab.points.len(), prefab.ropes.len()), (14, 4));
        let h = l.world.layout.helicopter.as_mut().unwrap();
        let net = h.net;
        let waiting = h.world(prefab.waiting);
        h.sync_time = 10.;
        assert!(!h.deployed(22.));
        assert!(h.deployed(22.001));
        for id in [a, b] {
            l.set_role(id, Role::Spectator);
            let (position, point) = l.world.helicopter_spawn(&mut l.server, 24.1, id).unwrap();
            assert_eq!(position, waiting);
            l.world.server_set_role(
                &mut l.server,
                id,
                PlayerRoleManager {
                    role: Role::NtfPrivate,
                    point,
                    ..Default::default()
                },
            );
            assert_eq!(
                l.world
                    .get::<crate::state::PlayerEffectsController>(id, 2)
                    .unwrap()
                    .values[60],
                1
            );
        }
        l.drain();
        let mut h = l.world.layout.helicopter.take().unwrap();
        h.tick(&mut l.world, &mut l.server, 24.1, 0.05);
        let rpc = l.outgoing(a, "Mirror.RpcMessage");
        let deploy = rpc.iter().find(|m| m[2..6] == net.to_le_bytes()).unwrap();
        assert_eq!(deploy[6], 1);
        assert_eq!(deploy[7..9], (-564248498i32 as u16).to_le_bytes());
        assert_eq!(deploy[13], l.world.player_id(b).unwrap() as u8);
        assert!(matches!(deploy[14], 1 | 3));
        assert!(deploy[15] < 14);
        assert_eq!(
            h.riders[1].landing,
            h.world(prefab.points[deploy[15] as usize])
        );
        let mut landed = vec![];
        for frame in 1..300 {
            h.tick(
                &mut l.world,
                &mut l.server,
                24.1 + frame as f64 * 0.05,
                0.05,
            );
            if frame == 18 {
                landed = h.riders.iter().map(|r| r.landing).collect();
                assert_ne!(landed[0], landed[1]);
            }
        }
        assert!(h.riders.is_empty());
        assert!(l.world.get::<Animator>(net, 0).unwrap().sync_time < 0.);
        for (id, position) in [a, b].into_iter().zip(landed) {
            assert_eq!(l.server.identity(id).unwrap().position, position);
            assert_eq!(
                l.world
                    .get::<crate::state::PlayerEffectsController>(id, 2)
                    .unwrap()
                    .values[60],
                0
            );
        }
    }
}
