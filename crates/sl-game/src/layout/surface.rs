//! The Chaos car of the Surface: ChaosCarAnimPlayer and the third person
//! DrivableChaosCar, whose front bumper kills, plus the EscapeBarrier it opens.
use crate::HashMap;
use super::{
    geometry::{pose, Pose},
    tables, Behaviour, Vec3, World,
};
use crate::{join::FIXED_STEP, roles::RoleTypeId as Role, unity_random};
use rapier3d::prelude::{ColliderHandle, Point, Rotation, Vector};
use serde::Deserialize;
use sl_core::Server;
use sl_mirror::{NetworkWriter, Result};
use std::collections::VecDeque;

/// The Surface room, the only one with an EscapeBarrier.
pub(super) const ROOM: u32 = 391249;
/// ChaosCarAnimPlayer.FixedUpdateSampleInterval of 0.02 s steps.
const FRAME_TIME: f64 = 0.03999999910593033;
/// ChaosCarSynchronizer.
const EVALUATION_DELAY: f64 = 0.15000000596046448;
const MAX_QUEUED: usize = 7;
const TARGET_QUEUED: f64 = 2.;
const CATCH_UP: f64 = 0.25;
const DELAY_RECOVERY: f64 = 0.1;

#[derive(Deserialize)]
struct Bar {
    key: u32,
    pose: (Vec3, [f32; 4]),
    axis: Vec3,
    /// _closedRotation and _openRotation.
    angles: [f32; 2],
    acceleration: [f32; 2],
    speed: [f32; 2],
    dampen: f32,
    spring: f32,
    pause: f32,
    threshold: f32,
    /// ChaosCarOpenFrame and ChaosCarCloseFrame.
    frames: [usize; 2],
}
/// EscapeBarrier._civilianDetectionRange under the pose of its transform.
#[derive(Deserialize)]
struct Range {
    pose: (Vec3, [f32; 4]),
    center: Vec3,
    half: Vec3,
}
/// Position and rotation of a ChaosCarFrame.
type Frame = [f32; 7];
#[derive(Deserialize)]
pub(super) struct Prefab {
    key: u32,
    parent: (Vec3, [f32; 4]),
    spawn: (Vec3, [f32; 4]),
    /// ChaosCarEffects._speedKillThld.
    kill_speed: f32,
    frames: Vec<Frame>,
    range: Range,
    bars: [Bar; 2],
}

/// EscapeBarrier._barrierOpenBitmask.
#[derive(Default)]
pub(super) struct Barrier(pub u8);
impl Behaviour for Barrier {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        if !initial {
            w.write_u64(dirty);
        }
        if initial || dirty & 1 != 0 {
            w.write_u8(self.0);
        }
        Ok(())
    }
}

/// EscapeBarrier.Barrier.
#[derive(Default)]
struct Motor {
    current: f32,
    target: f32,
    motor: f32,
    motor_velocity: f32,
    spring_velocity: f32,
    pause: f32,
    acceleration: f32,
    speed: f32,
}
impl Motor {
    fn set_target(&mut self, bar: &Bar, open: bool) {
        let target = bar.angles[usize::from(open)];
        if self.target == target {
            return;
        }
        if (self.target - self.motor).abs() > bar.threshold {
            self.pause = bar.pause;
            self.motor_velocity = 0.;
        }
        let mut random = unity_random::stream();
        self.acceleration = random.float(bar.acceleration[0], bar.acceleration[1]);
        self.speed = random.float(bar.speed[0], bar.speed[1]);
        self.target = target;
    }
    /// Returns whether the arm turned.
    fn step(&mut self, bar: &Bar) -> bool {
        if self.pause <= 0. {
            let left = self.target - self.motor;
            let wanted = if left < 0. { -self.speed } else { self.speed };
            let step = self.acceleration * FIXED_STEP;
            self.motor_velocity += (wanted - self.motor_velocity).clamp(-step, step);
            let next = self.motor + self.motor_velocity * FIXED_STEP;
            if left * (self.target - next) <= 0. {
                self.motor = self.target;
                self.motor_velocity = 0.;
            } else {
                self.motor = next;
            }
        } else {
            self.pause -= FIXED_STEP;
        }
        let pull = (self.motor - self.current) * bar.spring;
        self.spring_velocity += (pull - self.spring_velocity * bar.dampen) * FIXED_STEP;
        let before = self.current;
        self.current += self.spring_velocity * FIXED_STEP;
        (before - self.current).abs() > 1e-5
    }
}

/// ChaosCarSynchronizer and the ThirdpersonInstance of one driver.
struct Driven {
    handles: Vec<ColliderHandle>,
    scale: f32,
    /// _queuedFrames and _currentFrame with their times.
    queue: VecDeque<(f64, Frame)>,
    current: Option<(f64, Frame)>,
    last_queued: f64,
    offset: f64,
    at: Pose,
}

#[derive(Default)]
pub(super) struct Surface {
    room: Option<Pose>,
    barrier: Option<(u32, usize)>,
    motors: [Motor; 2],
    bars: [Vec<ColliderHandle>; 2],
    /// ChaosCarAnimPlayer._playbackSw and the colliders of its receiver.
    playback: Option<(f64, Vec<ColliderHandle>)>,
    driven: HashMap<u32, Driven>,
}
impl Surface {
    pub(super) fn place(&mut self, room: Pose, mut insert: impl FnMut(u32, Pose) -> Vec<ColliderHandle>) {
        self.room = Some(room);
        for (handles, bar) in self.bars.iter_mut().zip(&tables().chaos_car.bars) {
            *handles = insert(bar.key, room * pose(bar.pose.0, bar.pose.1));
        }
    }
    pub(super) fn bind(&mut self, net: u32, component: usize) {
        self.barrier = Some((net, component));
    }
}

fn frame_pose(f: &Frame) -> Pose {
    pose([f[0], f[1], f[2]], [f[3], f[4], f[5], f[6]])
}
/// The local pose and speed ChaosCarDataReceiver.Apply gets out of two frames.
fn blend(prev: &Frame, next: &Frame, t: f32) -> (Pose, f32) {
    let (a, b) = (frame_pose(prev), frame_pose(next));
    let moved = (a.translation.vector - b.translation.vector).norm() / FIXED_STEP;
    let at = a.translation.vector.lerp(&b.translation.vector, t);
    let turn = a.rotation.try_slerp(&b.rotation, t, 1e-6).unwrap_or(a.rotation);
    (Pose::from_parts(at.into(), turn), moved / 2.)
}

impl World {
    /// ChaosWaveAnimation.OnWaveTriggered: ChaosCarAnimPlayer.Play.
    pub(crate) fn play_chaos_car(&mut self) {
        let Some(room) = self.layout.surface.room else { return };
        let car = &tables().chaos_car;
        let handles = match self.layout.surface.playback.take() {
            Some((_, handles)) => handles,
            None => {
                let (at, _) = blend(&car.frames[0], &car.frames[0], 0.);
                self.layout.scene.instantiate(car.key, room * pose(car.parent.0, car.parent.1) * at)
            }
        };
        self.layout.surface.playback = Some((0., handles));
    }

    /// ChaosCarAnimPlayer.Update and ChaosCarSynchronizer.LateUpdate.
    pub(crate) fn update_chaos_cars(&mut self, now: f64, dt: f32) {
        let Some(room) = self.layout.surface.room else { return };
        let car = &tables().chaos_car;
        let parent = room * pose(car.parent.0, car.parent.1);
        if let Some((elapsed, handles)) = self.layout.surface.playback.as_mut() {
            *elapsed += f64::from(dt);
            let at = *elapsed / FRAME_TIME;
            if at >= (car.frames.len() - 1) as f64 {
                let handles = std::mem::take(handles);
                self.layout.surface.playback = None;
                self.layout.scene.remove(&handles);
            } else {
                let frame = at as usize;
                self.chaos_car_frame = frame;
                let (at, speed) = blend(&car.frames[frame], &car.frames[frame + 1], (at - frame as f64) as f32);
                self.layout.scene.drive(car.key, handles, parent * at, 1., speed > car.kill_speed);
            }
        }
        for driven in self.layout.surface.driven.values_mut() {
            let Some(mut current) = driven.current else { continue };
            let extra = driven.queue.len() as f64 - TARGET_QUEUED;
            if extra > 0. {
                driven.offset += f64::from(dt) * extra * CATCH_UP;
            } else if extra < 0. {
                driven.offset = (driven.offset - f64::from(dt) * DELAY_RECOVERY).max(0.);
            }
            let time = now - EVALUATION_DELAY + driven.offset;
            while driven.queue.front().is_some_and(|f| f.0 <= time) {
                current = driven.queue.pop_front().unwrap();
            }
            driven.current = Some(current);
            let next = driven.queue.front().copied().unwrap_or(current);
            let t = ((time - current.0) / (next.0 - current.0)).clamp(0., 1.);
            let (at, speed) = blend(&current.1, &next.1, if t.is_nan() { 0. } else { t as f32 });
            driven.at = parent * at;
            self.layout.scene.drive(car.key, &driven.handles, driven.at, driven.scale, speed > car.kill_speed);
        }
    }

    /// ChaosCarRole.SpawnObject and ResetObject.
    pub(crate) fn chaos_car_role(&mut self, id: u32, role: Role) {
        if let Some(driven) = self.layout.surface.driven.remove(&id) {
            self.layout.scene.remove(&driven.handles);
        }
        // Dummies are IsControllable and simulate a first person instance.
        if role != Role::DrivableChaosCar || self.is_dummy(id) {
            return;
        }
        let Some(room) = self.layout.surface.room else { return };
        let car = &tables().chaos_car;
        let at = room * pose(car.spawn.0, car.spawn.1);
        let handles = self.layout.scene.instantiate(car.key, at);
        self.layout.scene.drive(car.key, &handles, at, 1., false);
        let driven = Driven { handles, scale: 1., queue: VecDeque::new(), current: None, last_queued: 0., offset: 0., at };
        self.layout.surface.driven.insert(id, driven);
    }

    /// ChaosCarDataReceiver.SetScale.
    pub(crate) fn scale_chaos_car(&mut self, id: u32, scale: f32) {
        let car = &tables().chaos_car;
        if let Some(driven) = self.layout.surface.driven.get_mut(&id) {
            driven.scale = scale;
            self.layout.scene.drive(car.key, &driven.handles, driven.at, scale, false);
        }
    }

    /// ChaosCarSynchronizer.ClientProcessRpc on the host.
    pub(crate) fn queue_chaos_car_frame(&mut self, id: u32, now: f64, frame: Frame) {
        let Some(driven) = self.layout.surface.driven.get_mut(&id) else { return };
        if frame.iter().any(|v| !v.is_finite()) {
            return;
        }
        let time = driven.last_queued + 0.04;
        if driven.current.is_none() || time <= now - EVALUATION_DELAY + driven.offset {
            driven.queue.clear();
            driven.offset = 0.;
            driven.last_queued = now;
            driven.current = Some((now, frame));
        } else {
            driven.last_queued = time;
            while driven.queue.len() >= MAX_QUEUED {
                driven.current = driven.queue.pop_front();
            }
            driven.queue.push_back((time, frame));
        }
    }

    /// EscapeBarrier.FixedUpdate.
    pub(crate) fn update_escape_barrier(&mut self, srv: &Server) {
        let (Some((net, component)), Some(room)) = (self.layout.surface.barrier, self.layout.surface.room) else {
            return;
        };
        let car = &tables().chaos_car;
        // CullingMath.TransformBounds.
        let range = &car.range;
        let at = room * pose(range.pose.0, range.pose.1);
        let center = at * Point::from(range.center);
        let half = at.rotation.to_rotation_matrix().matrix().abs() * Vector::from(range.half);
        let civilian = self.sessions.keys().any(|&id| {
            self.current_role(id).is_some_and(|r| matches!(r.role, Role::ClassD | Role::Scientist))
                && srv.identity(id).is_some_and(|i| {
                    let d = Point::from(i.position) - center;
                    (0..3).all(|k| d[k].abs() <= half[k])
                })
        });
        let mut mask = 0;
        for (i, bar) in car.bars.iter().enumerate() {
            let [open, close] = bar.frames;
            mask |= u8::from(civilian || (open..=close).contains(&self.chaos_car_frame)) << i;
        }
        if self.get::<Barrier>(net, component).is_some_and(|b| b.0 != mask) {
            self.edit::<Barrier>(net, component, 1).0 = mask;
        }
        for (i, bar) in car.bars.iter().enumerate() {
            let motor = &mut self.layout.surface.motors[i];
            motor.set_target(bar, mask & (1 << i) != 0);
            if motor.step(bar) {
                let turn = Rotation::new(Vector::from(bar.axis) * motor.current.to_radians());
                let at = room * pose(bar.pose.0, bar.pose.1) * turn;
                self.layout.scene.relocate(bar.key, &self.layout.surface.bars[i], at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    async fn surface(count: usize) -> Lobby {
        let config = sl_config::GameConfig { map_seed: 1, spawn_protect_enabled: false, ..Default::default() };
        let mut l = Lobby::new(count, config).await;
        l.world.spawn_host(&mut l.server);
        l.server.begin_frame();
        l.drain();
        l
    }
    fn mask(l: &Lobby) -> u8 {
        let (net, component) = l.world.layout.surface.barrier.unwrap();
        l.world.get::<Barrier>(net, component).unwrap().0
    }
    fn arm(l: &Lobby, i: usize) -> f32 {
        l.world.layout.scene.center(l.world.layout.surface.bars[i][0])[1]
    }
    fn wait(l: &mut Lobby, seconds: f32) {
        for _ in 0..(seconds / FIXED_STEP) as usize {
            l.world.update_escape_barrier(&l.server);
        }
    }

    #[tokio::test]
    async fn civilians_in_range_lift_the_barriers() {
        let mut l = surface(1).await;
        let id = l.players[0];
        let range = &tables().chaos_car.range;
        let room = l.world.layout.surface.room.unwrap();
        let inside = room * pose(range.pose.0, range.pose.1) * Point::from(range.center);
        l.set_role(id, Role::ClassD);
        wait(&mut l, 1.);
        assert_eq!(mask(&l), 0);
        let closed = [arm(&l, 0), arm(&l, 1)];
        l.server.identity_mut(id).unwrap().position = inside.coords.into();
        wait(&mut l, 6.);
        assert_eq!(mask(&l), 3);
        for (i, &low) in closed.iter().enumerate() {
            assert!((arm(&l, i) - low - 2.).abs() < 0.1, "{} {low}", arm(&l, i));
        }
        l.set_role(id, Role::ChaosRifleman);
        l.server.identity_mut(id).unwrap().position = inside.coords.into();
        wait(&mut l, 6.);
        assert_eq!(mask(&l), 0);
        assert!((arm(&l, 0) - closed[0]).abs() < 0.01);
    }

    #[tokio::test]
    async fn the_chaos_car_opens_both_gates_and_runs_players_over() {
        let mut l = surface(1).await;
        let count = |l: &Lobby| l.world.layout.scene.pit_centers().len();
        let before = count(&l);
        l.world.play_chaos_car();
        let mut opened = Vec::new();
        let mut deadly = 0;
        for _ in 0..36 * 50 {
            l.world.update_chaos_cars(0., 0.02);
            l.world.update_escape_barrier(&l.server);
            deadly = deadly.max(count(&l) - before);
            if opened.last() != Some(&mask(&l)) {
                opened.push(mask(&l));
            }
        }
        assert_eq!((opened, deadly), (vec![0, 1, 0, 2, 0], 1));
        assert!(l.world.layout.surface.playback.is_none());
        assert_eq!(count(&l), before);
        assert_eq!(l.world.chaos_car_frame, tables().chaos_car.frames.len() - 2);
    }

    #[tokio::test]
    async fn a_driven_car_kills_with_its_front_bumper_only_when_fast() {
        let mut l = surface(2).await;
        let (driver, victim) = (l.players[0], l.players[1]);
        l.set_role(driver, Role::DrivableChaosCar);
        l.set_role(victim, Role::ClassD);
        let car = &tables().chaos_car;
        let run = |l: &mut Lobby, start: f64, step: f32| {
            let mut frame = car.frames[400];
            let mut hits = 0;
            for i in 0..100 {
                let now = start + f64::from(i) * 0.04;
                frame[0] += step;
                l.world.queue_chaos_car_frame(driver, now, frame);
                l.world.update_chaos_cars(now, 0.04);
                let driven = &l.world.layout.surface.driven[&driver];
                let bumper = driven.at * Point::from(Vector::new(0., 0.88, 2.48) * driven.scale);
                hits += usize::from(!l.world.layout.scene.pits(bumper.coords.into(), 0.4, 0.3).is_empty());
            }
            hits
        };
        assert_eq!(run(&mut l, 100., 0.02), 0);
        assert!(run(&mut l, 200., 0.2) > 50);
        l.world.scale_chaos_car(driver, 2.);
        assert!(run(&mut l, 300., 0.2) > 50);
        let handle = l.world.layout.surface.driven[&driver].handles[0];
        assert!(l.world.layout.scene.colliders.contains(handle));
        l.set_role(driver, Role::Spectator);
        assert!(!l.world.layout.scene.colliders.contains(handle));
    }
}
