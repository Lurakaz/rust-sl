//! SCP-173: Scp173ObserversTracker, Scp173BlinkTimer, Scp173MovementModule,
//! Scp173BreakneckSpeedsAbility, Scp173TeleportAbility, Scp173SnapAbility,
//! Scp173TantrumAbility and Scp173AudioPlayer.
use super::{Role, World};
use crate::{
    damage::{translations, DamageHandler, KILL},
    layout::geometry::{self, NATIVE_PLAYER_NO_SCP_ONLY},
    roles::{is_enemy, Team},
    subroutines::{AbilityCooldown, Recipients},
};
use rapier3d::{
    na::{Quaternion, UnitQuaternion},
    prelude::Vector,
};
use sl_core::Server;
use sl_mirror::{NetworkReader, NetworkWriter};
use sl_plugin::api::{Hazard, Player};

// Serialized Scp173ObserversTracker fields (Scp173 role prefab).
const MODEL_WIDTH: f32 = 1.44;
const MAX_VIEW_DISTANCE: f32 = 28.8;
const REFERENCE_POINTS: [[f32; 2]; 5] = [
    [0., 1.08],
    [0., -0.864],
    [0., 0.684],
    [0.5256, 0.5616],
    [-0.5256, 0.5616],
];
const WIDTH_MULTIPLIER: f32 = 0.2;
// Scp173BlinkTimer.
const COOLDOWN_BASELINE: f32 = 3.;
const SUSTAIN_TIME: f64 = 2.;
// Scp173BreakneckSpeedsAbility.
const BREAKNECK_RECHARGE: f64 = 40.;
const STARE_LIMIT: f32 = 10.;
const BREAKNECK_MINIMAL: f32 = 1.;
// Scp173MovementModule.
/// Reach past the controller radius in UpdateGlassBreaking.
const GLASS_REACH: f32 = 0.3;
/// Scp173TeleportAbility.GlassDestroyRadius.
const GLASS_DESTROY_RADIUS: f32 = 0.8;
const SERVER_STOP_TIME: f64 = 0.4;
const TP_PILOT_RADIUS: f32 = 0.025;
const FLOOR_HEIGHT: f32 = 3.6;
const CEIL_HEIGHT: f32 = 7.2;
const FLOOR_DOT: f32 = 0.15;
// Scp173TeleportAbility.
const BLINK_DISTANCE: f32 = 8.;
const BREAKNECK_DISTANCE: f32 = 1.8;
pub(super) const KILL_RADIUS_SQR: f32 = 1.66;
pub(super) const KILL_HEIGHT: f32 = 2.2;
/// CmdTeleportData.
pub(super) const AIMING: u8 = 1;
pub(super) const WANTS_TO_TELEPORT: u8 = 2;
// Scp173SnapAbility.
const SNAP_DISTANCE: f32 = 1.5;
// Scp173TantrumAbility.
const TANTRUM_COOLDOWN: f64 = 30.;
const TANTRUM_RAY: f32 = 3.;
const TANTRUM_HEIGHT: f32 = 1.25;
// Scp173AudioPlayer sounds: Hit 55, Teleport 55, Snap 80.
pub(crate) const SOUND_HIT: u8 = 0;
const SOUND_TELEPORT: u8 = 1;
const SOUND_SNAP: u8 = 2;
const SOUND_DISTANCE: [f32; 3] = [55., 55., 80.];

pub(super) struct Statue {
    observers: Vec<u32>,
    /// Scp173ObserversTracker.SimulatedStare end time and _simulatedTargets.
    pub(super) simulated_until: f64,
    simulated: i32,
    current: i32,
    total_cooldown: f32,
    initial_stop: f64,
    end_sustain: f64,
    /// Breakneck `_duration` start while IsActive.
    breakneck: Option<f64>,
    auto_disable: f32,
    pub(super) breakneck_cd: AbilityCooldown,
    pub(super) tantrum_cd: AbilityCooldown,
    cmd: u8,
    sound: u8,
    sound_pos: [f32; 3],
    /// `_lookStopwatch` restart time.
    moving_at: f64,
    normal: f32,
    fast: f32,
    jump: f32,
}

impl Statue {
    fn new(now: f64, speeds: [f32; 5]) -> Self {
        let mut breakneck_cd = AbilityCooldown::default();
        // Scp173BreakneckSpeedsAbility.SpawnObject.
        breakneck_cd.trigger(now, BREAKNECK_RECHARGE);
        Self {
            observers: Vec::new(),
            simulated_until: 0.,
            simulated: 0,
            current: 0,
            total_cooldown: 0.,
            initial_stop: 0.,
            end_sustain: 0.,
            breakneck: None,
            auto_disable: 0.,
            breakneck_cd,
            tantrum_cd: AbilityCooldown::default(),
            cmd: 0,
            sound: 0,
            sound_pos: [0.; 3],
            moving_at: now,
            normal: speeds[2],
            fast: speeds[3],
            jump: speeds[4],
        }
    }
    fn elapsed(&self, now: f64) -> f32 {
        self.breakneck.map_or(0., |s| (now - s) as f32)
    }
    fn total_cooldown_server(&self) -> f32 {
        self.total_cooldown * if self.breakneck.is_some() { 0.5 } else { 1. }
    }
    fn remaining_blink_cooldown(&self, now: f64) -> f32 {
        ((self.initial_stop + f64::from(self.total_cooldown_server()) - now) as f32).max(0.)
    }
    fn remaining_sustain_percent(&self, now: f64) -> f32 {
        if self.end_sustain != -1. {
            ((self.end_sustain - now) as f32).clamp(0., 2.) / 2.
        } else {
            1.
        }
    }
    pub(super) fn ability_ready(&self, now: f64) -> bool {
        self.remaining_sustain_percent(now) > 0. && self.remaining_blink_cooldown(now) <= 0.
    }
    fn observed(&self) -> bool {
        self.current > 0
    }
    fn effective_blink_distance(&self) -> f32 {
        BLINK_DISTANCE * if self.breakneck.is_some() { BREAKNECK_DISTANCE } else { 1. }
    }
}

/// Values a ServerWriteRpc needs that live outside the statue.
#[derive(Clone, Copy)]
struct Snapshot {
    now: f64,
    position: [f32; 3],
}

const BLINK_TIMER: &str = "Scp173BlinkTimer";
const OBSERVERS: &str = "Scp173ObserversTracker";
pub(super) const BREAKNECK: &str = "Scp173BreakneckSpeedsAbility";
const TELEPORT: &str = "Scp173TeleportAbility";
pub(super) const TANTRUM: &str = "Scp173TantrumAbility";
const AUDIO: &str = "Scp173AudioPlayer";

impl World {
    /// SpawnObject/ResetObject of every SCP-173 subroutine.
    pub(crate) fn scp173_role_change(&mut self, srv: &Server, id: u32, role: Role) {
        self.movement.statues.remove(&id);
        if role != Role::Scp173 {
            return;
        }
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        self.movement
            .statues
            .insert(id, Statue::new(srv.local_time(), m.speeds));
    }

    fn snapshot(&self, srv: &Server, id: u32) -> Snapshot {
        Snapshot {
            now: srv.local_time(),
            position: srv.identity(id).map_or([0.; 3], |i| i.position),
        }
    }

    fn write_173(&self, id: u32, class: &str, s: Snapshot, w: &mut NetworkWriter) {
        let Some(st) = self.movement.statues.get(&id) else {
            return;
        };
        match class {
            AUDIO => {
                w.write_u8(st.sound);
                self.write_relative_position(w, st.sound_pos);
            }
            BLINK_TIMER => {
                w.write_f64(st.initial_stop);
                w.write_f64(st.end_sustain);
                w.write_f32(st.total_cooldown_server());
            }
            OBSERVERS => w.write_u8(st.current.clamp(0, 255) as u8),
            TANTRUM => st.tantrum_cd.write(w),
            BREAKNECK => {
                w.write_bool(st.breakneck.is_some());
                if st.breakneck.is_none() {
                    st.breakneck_cd.write(w);
                } else if st.auto_disable > 0. {
                    let ms = ((st.auto_disable - st.elapsed(s.now)) * 1000.).clamp(0., 65535.);
                    w.write_u16(ms.round_ties_even() as u16);
                } else {
                    w.write_u16(0);
                }
            }
            TELEPORT => {
                w.write_u8(st.cmd);
                if st.cmd & WANTS_TO_TELEPORT == WANTS_TO_TELEPORT {
                    self.write_relative_position(w, s.position);
                }
            }
            _ => {}
        }
    }

    pub(super) fn sync_173(&self, srv: &mut Server, id: u32, class: &str, to: Recipients) {
        let s = self.snapshot(srv, id);
        self.server_send_rpc(srv, id, class, to, |w| self.write_173(id, class, s, w));
    }

    /// Scp173ObserversTracker.IsObservedBy(target, widthMultiplier).
    fn observed_by(&self, srv: &Server, id: u32, target: u32, width: f32) -> bool {
        let Some(position) = srv.identity(id).map(|i| Vector::from(i.position)) else {
            return false;
        };
        let mut range = MAX_VIEW_DISTANCE;
        if self.layout.surface(position.into()) {
            range *= 2.;
        }
        if !self.vision(srv, target, position, MODEL_WIDTH, range, false, None, true) {
            return false;
        }
        let (Some(camera), Some(m)) = (self.camera(srv, target), self.movement.motors.get(&target))
        else {
            return false;
        };
        let (s, c) = m.yaw(&self.layout).to_radians().sin_cos();
        let right = Vector::new(c, 0., -s);
        REFERENCE_POINTS.iter().any(|[x, y]| {
            let point = position + right * (x * width) + Vector::y() * *y;
            let scene = &self.layout.scene;
            !scene.obstructed(point.into(), camera.into(), geometry::SCP_VISION)
                && !scene.obstructed(position.into(), point.into(), geometry::SCP_VISION)
        })
    }

    /// Scp173ObserversTracker.UpdateObservers.
    pub(super) fn update_173_observers(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        let Some(st) = self.movement.statues.get(&id) else {
            return;
        };
        let prev = st.current;
        let mut observers = st.observers.clone();
        let mut count = prev;
        // Scp173ObserversTracker.CheckRemovedPlayer for destroyed hubs.
        let before = observers.len();
        observers.retain(|o| ids.contains(o));
        count -= (before - observers.len()) as i32;
        let simulated = i32::from(st.simulated_until > srv.local_time());
        count += simulated - st.simulated;
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        let player = Player(id);
        let team = Team::Scps;
        for &hub in ids {
            let enemy = self
                .current_role(hub)
                .is_some_and(|r| is_enemy(team, r.role.team()));
            let known = observers.contains(&hub);
            if !enemy {
                if known {
                    observers.retain(|&v| v != hub);
                    count -= 1;
                    removed.push(hub);
                }
                continue;
            }
            let sees = self.observed_by(srv, id, hub, WIDTH_MULTIPLIER);
            if sees && !known {
                if allowed!(self, srv, Scp173AddingObserver { player, target: Player(hub) }) {
                    observers.push(hub);
                    count += 1;
                    added.push(hub);
                }
            } else if !sees && known {
                observers.retain(|&v| v != hub);
                count -= 1;
                removed.push(hub);
            }
        }
        let st = self.movement.statues.get_mut(&id).unwrap();
        st.observers = observers;
        st.simulated = simulated;
        if count != prev {
            st.current = count;
            self.blink_observers_changed(srv, id, prev, count);
        }
        self.sync_173(srv, id, OBSERVERS, Recipients::Ready);
        for hub in added {
            tell!(self, srv, Scp173AddedObserver { player, target: Player(hub) });
        }
        for hub in removed {
            tell!(self, srv, Scp173RemovedObserver { player, target: Player(hub) });
        }
    }

    /// Scp173BlinkTimer.OnObserversChanged.
    fn blink_observers_changed(&mut self, srv: &mut Server, id: u32, prev: i32, current: i32) {
        let now = srv.local_time();
        let st = self.movement.statues.get_mut(&id).unwrap();
        if prev == 0 && st.remaining_sustain_percent(now) == 0. {
            st.initial_stop = now;
            st.total_cooldown = COOLDOWN_BASELINE;
        }
        st.end_sustain = if current > 0 { -1. } else { now + SUSTAIN_TIME };
        self.sync_173(srv, id, BLINK_TIMER, Recipients::Ready);
    }

    /// Scp173BreakneckSpeedsAbility.IsActive setter on the server.
    fn set_breakneck(&mut self, srv: &mut Server, id: u32, active: bool) {
        let now = srv.local_time();
        let st = self.movement.statues.get_mut(&id).unwrap();
        if st.breakneck.is_some() == active {
            return;
        }
        let player = Player(id);
        if !allowed!(self, srv, Scp173ChangingSpeed { player, active }) {
            return;
        }
        let st = self.movement.statues.get_mut(&id).unwrap();
        if active {
            st.breakneck = Some(now);
            st.auto_disable = 0.;
        } else {
            st.breakneck = None;
            st.breakneck_cd.trigger(now, BREAKNECK_RECHARGE);
        }
        self.sync_173(srv, id, BREAKNECK, Recipients::Ready);
        // OnToggled: the blink timer resends its halved cooldown.
        self.sync_173(srv, id, BLINK_TIMER, Recipients::Ready);
        tell!(self, srv, Scp173ChangedSpeed { player, active });
    }

    /// Per-frame SCP-173 server logic before the motor moves.
    pub(super) fn tick_173(&mut self, srv: &mut Server, id: u32, ids: &[u32]) {
        if !self.movement.statues.contains_key(&id) {
            return;
        }
        // Subroutine Update order: ObserversTracker, then BreakneckSpeeds.
        self.update_173_observers(srv, id, ids);
        let now = srv.local_time();
        let st = self.movement.statues.get_mut(&id).unwrap();
        if st.breakneck.is_some() {
            if st.auto_disable > 0. {
                if st.elapsed(now) >= st.auto_disable {
                    self.set_breakneck(srv, id, false);
                }
            } else if st.observed() {
                st.auto_disable = st.elapsed(now) + STARE_LIMIT;
                self.sync_173(srv, id, BREAKNECK, Recipients::Ready);
            }
        }
        // Scp173MovementModule.UpdateMovement with ServerSpeed.
        let st = self.movement.statues.get_mut(&id).unwrap();
        let target = if st.observed() {
            0.
        } else if st.breakneck.is_some() {
            st.fast
        } else {
            st.normal
        };
        let speed = if target > 0. {
            st.moving_at = now;
            target
        } else if now - st.moving_at < SERVER_STOP_TIME {
            st.normal
        } else {
            0.
        };
        let (normal, jump) = (st.normal, st.jump);
        if let Some(m) = self.movement.motors.get_mut(&id) {
            m.speeds[1..4].fill(speed);
            m.speeds[4] = if speed < normal { 0. } else { jump };
        }
        // Scp173MovementModule.UpdateGlassBreaking.
        let breakneck = self.movement.statues[&id].breakneck.is_some();
        if let (true, Some(m), Some(at)) = (breakneck, self.movement.motors.get(&id), srv.identity(id)) {
            let dir = m.frame_move(&self.layout, at.position, 1. / 60.);
            if let Some(dir) = dir.try_normalize(1e-6) {
                let ray = rapier3d::prelude::Ray::new(at.position.into(), dir);
                let reach = m.body().1 + GLASS_REACH;
                if let Some((window, _)) = self.layout.scene.raycast_glass(ray, reach) {
                    let attacker = self.footprint(id);
                    self.damage_window(srv, window, self.window_health(window), Some(&attacker));
                }
            }
        }
    }

    /// Scp173BreakneckSpeedsAbility.ServerProcessCmd.
    fn breakneck_cmd(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let st = &self.movement.statues[&id];
        if st.breakneck.is_some() {
            if st.elapsed(now) >= BREAKNECK_MINIMAL {
                self.set_breakneck(srv, id, false);
            }
        } else if st.breakneck_cd.is_ready(now) {
            self.set_breakneck(srv, id, true);
        }
    }

    /// Scp173AudioPlayer.ServerSendSound.
    pub(crate) fn scp173_sound(&mut self, srv: &mut Server, id: u32, sound: u8) {
        let Some(position) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        let Some(st) = self.movement.statues.get_mut(&id) else {
            return;
        };
        st.sound = sound;
        st.sound_pos = position;
        let range = SOUND_DISTANCE[usize::from(sound)];
        let s = self.snapshot(srv, id);
        let positions: crate::HashMap<u32, [f32; 3]> = self
            .hub_ids()
            .into_iter()
            .filter(|h| self.movement.active(*h))
            .filter_map(|h| srv.identity(h).map(|i| (h, i.position)))
            .collect();
        self.server_send_rpc_where(
            srv,
            id,
            AUDIO,
            |hub| {
                positions.get(&hub).is_none_or(|p| {
                    (Vector::from(*p) - Vector::from(position)).norm_squared() <= range * range
                })
            },
            |w| self.write_173(id, AUDIO, s, w),
        );
    }

    /// Native ray: Physics.Raycast ignoring hits where the origin starts inside.
    fn ray_173(&self, from: Vector<f32>, motion: Vector<f32>, mask: u32) -> Option<sl_physics::Contact> {
        self.layout
            .scene
            .sphere_cast(from.into(), 0., motion, mask)
            .filter(|c| c.distance > 0.)
    }

    /// Scp173MovementModule.TryGetTeleportPos and CheckTeleportPosition.
    fn teleport_position(
        &self,
        id: u32,
        camera: Vector<f32>,
        forward: Vector<f32>,
        max: f32,
    ) -> Option<Vector<f32>> {
        let mask = NATIVE_PLAYER_NO_SCP_ONLY;
        let scene = &self.layout.scene;
        let (point, normal) = match scene.sphere_cast(camera.into(), TP_PILOT_RADIUS, forward * max, mask)
        {
            Some(c) => (camera + forward * c.distance - c.normal * TP_PILOT_RADIUS, c.normal),
            None => (camera + forward * max, Vector::y()),
        };
        let (half, radius) = self.movement.motors.get(&id)?.body();
        let lift = radius * 1.2;
        let center = point + normal * lift;
        if scene.overlap(center.into(), radius, mask) || self.ray_173(point, normal * lift, mask).is_some() {
            return None;
        }
        let floor = scene.sphere_cast(center.into(), radius, -Vector::y() * FLOOR_HEIGHT, mask)?;
        scene.sphere_cast(
            center.into(),
            radius * 0.5,
            -Vector::y() * (floor.distance + 0.6),
        mask,
        )?;
        if floor.normal.y < FLOOR_DOT {
            return None;
        }
        let floor_point = center - Vector::y() * floor.distance - floor.normal * radius;
        let ceiling = scene
            .sphere_cast(center.into(), radius, Vector::y() * CEIL_HEIGHT, mask)
            .map_or(center + Vector::y() * CEIL_HEIGHT, |c| {
                center + Vector::y() * c.distance - c.normal * radius
            });
        if (floor_point.y - ceiling.y).abs() < half * 2. {
            return None;
        }
        // IsHazardousCollider.
        if self.hazardous(floor_point.into(), radius) {
            return None;
        }
        Some(floor_point + (floor.normal - Vector::y()) * radius)
    }

    /// Scp173BreakneckSpeedsAbility.IsActive.
    pub(super) fn speeding(&self, id: u32) -> bool {
        self.movement.statues.get(&id).is_some_and(|s| s.breakneck.is_some())
    }
    /// HasDataFlag(CmdTeleportData.Aiming).
    pub(super) fn blink_aiming(&self, id: u32) -> bool {
        self.movement.statues.get(&id).is_some_and(|s| s.cmd & AIMING != 0)
    }
    /// TryGetTeleportPos with EffectiveBlinkDistance, and that distance.
    pub(super) fn blink_destination(&self, srv: &Server, id: u32, forward: Vector<f32>) -> Option<(Vector<f32>, f32)> {
        let distance = self.movement.statues.get(&id)?.effective_blink_distance();
        Some((self.teleport_position(id, self.camera(srv, id)?, forward, distance)?, distance))
    }
    /// Scp173TeleportAbility.ServerProcessCmd.
    fn teleport_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(cmd) = r.read_u8() else {
            return;
        };
        let now = srv.local_time();
        let st = self.movement.statues.get_mut(&id).unwrap();
        st.cmd = cmd;
        if cmd & WANTS_TO_TELEPORT != WANTS_TO_TELEPORT {
            self.sync_173(srv, id, TELEPORT, Recipients::Ready);
            return;
        }
        if !st.ability_ready(now) {
            return;
        }
        let previous = st.observers.clone();
        st.cmd = 0;
        self.sync_173(srv, id, TELEPORT, Recipients::Ready);
        self.movement.statues.get_mut(&id).unwrap().cmd = cmd;
        let (Ok(x), Ok(y), Ok(z), Ok(w), Ok(distance)) =
            (r.read_f32(), r.read_f32(), r.read_f32(), r.read_f32(), r.read_f32())
        else {
            return;
        };
        let rotation = Quaternion::new(w, x, y, z);
        if !rotation.norm_squared().is_finite() || rotation.norm_squared() < 1e-8 {
            return;
        }
        let forward = UnitQuaternion::new_normalize(rotation) * Vector::z();
        let Some(destination) = self.try_blink(srv, id, forward, distance) else {
            return;
        };
        let mut audience = previous;
        for o in &self.movement.statues[&id].observers {
            if !audience.contains(o) {
                audience.push(*o);
            }
        }
        let s = self.snapshot(srv, id);
        self.server_send_rpc_where(
            srv,
            id,
            TELEPORT,
            |hub| audience.contains(&hub),
            |w| self.write_173(id, TELEPORT, s, w),
        );
        self.scp173_sound(srv, id, SOUND_TELEPORT);
        if self.movement.statues[&id].breakneck.is_some() {
            return;
        }
        let at = srv.identity(id).map_or([0.; 3], |i| i.position);
        let panes = self.layout.scene.glass_in_sphere(at.into(), GLASS_DESTROY_RADIUS);
        self.shatter_windows(srv, panes, &self.footprint(id));
        let Ok(Some(target)) = self.read_hub(r) else {
            return;
        };
        let Some(role) = self.current_role(target).map(|r| r.role) else {
            return;
        };
        if !is_enemy(Team::Scps, role.team()) || !self.movement.active(target) {
            return;
        }
        let Some(target_pos) = srv.identity(target).map(|i| Vector::from(i.position)) else {
            return;
        };
        let (mut lo, mut hi) = self.tracer_bounds_ignoring_teleports(srv, target, 0.4);
        lo = lo.inf(&(target_pos - Vector::y() * KILL_HEIGHT * 0.5));
        hi = hi.sup(&(target_pos + Vector::y() * KILL_HEIGHT * 0.5));
        let own = Vector::from(srv.identity(id).map_or([0.; 3], |i| i.position));
        let closest = own.sup(&lo).inf(&hi);
        if (closest - own).norm_squared() > KILL_RADIUS_SQR
            || self
                .layout
                .scene
                .obstructed(destination.into(), target_pos.into(), geometry::ATTACK)
        {
            return;
        }
        if self.snap_kill(srv, id, target) {
            self.scp173_sound(srv, id, SOUND_SNAP);
        }
    }

    fn snap_kill(&mut self, srv: &mut Server, id: u32, target: u32) -> bool {
        let (player, hub) = (Player(id), Player(target));
        if !allowed!(self, srv, Scp173Snapping { player, target: hub }) {
            return false;
        }
        let handler = DamageHandler::scp(self.footprint(id), KILL, translations::SCP173);
        if self.deal_damage(srv, target, handler) {
            self.hitmarker(srv, id, true);
            tell!(self, srv, Scp173Snapped { player, target: hub });
            return true;
        }
        false
    }

    /// Scp173TeleportAbility.TryBlink and Scp173BlinkTimer.ServerBlink.
    fn try_blink(
        &mut self,
        srv: &mut Server,
        id: u32,
        forward: Vector<f32>,
        distance: f32,
    ) -> Option<Vector<f32>> {
        let now = srv.local_time();
        let st = &self.movement.statues[&id];
        let max = crate::clamp(distance, 0., st.effective_blink_distance());
        if !st.ability_ready(now) {
            return None;
        }
        let camera = self.camera(srv, id)?;
        let destination = self.teleport_position(id, camera, forward, max)?;
        let half = self.movement.motors.get(&id)?.body().0;
        let before = self.movement.statues[&id].current;
        let player = Player(id);
        let position = <[f32; 3]>::from(destination + Vector::y() * half).into();
        let asked = ask!(self, srv, Scp173Teleporting { player, position })?;
        let position = crate::plugins::point(asked.position);
        let destination = Vector::from(position) - Vector::y() * half;
        self.override_position(srv, id, position);
        self.movement.statues.get_mut(&id).unwrap().initial_stop = now;
        let ids = self.hub_ids();
        self.update_173_observers(srv, id, &ids);
        if before == self.movement.statues[&id].current {
            self.sync_173(srv, id, BLINK_TIMER, Recipients::Ready);
        }
        tell!(self, srv, Scp173Teleported { player, position: asked.position });
        Some(destination)
    }

    /// Scp173SnapAbility.ServerProcessCmd.
    fn snap_cmd(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(Some(target)) = self.read_hub(r) else {
            return;
        };
        let st = &self.movement.statues[&id];
        if st.observed() || st.breakneck.is_some() || !self.movement.active(target) {
            return;
        }
        let (Some(target_claim), Some(owner_claim)) = (self.read_position(r), self.read_position(r))
        else {
            return;
        };
        let mut component = || r.read_i8().ok().map(|v| f32::from(v) / 127.);
        let (Some(x), Some(y), Some(z), Some(w)) = (component(), component(), component(), component())
        else {
            return;
        };
        let rotation = Quaternion::new(w, x, y, z);
        if !rotation.norm_squared().is_finite() || rotation.norm_squared() < 1e-8 {
            return;
        }
        let Some(target_pos) = self.backtracked_position(srv, target, target_claim, 0.4, 0., true)
        else {
            return;
        };
        let Some(owner) = self.backtracked_position(srv, id, owner_claim, 0.1, 0.2, true) else {
            return;
        };
        let camera = Vector::from(owner) + Vector::y() * self.movement.motors[&id].camera_height();
        let forward = UnitQuaternion::new_normalize(rotation) * Vector::z();
        if let Some(hit) = self.snap_raycast(srv, id, camera, forward, target, target_pos.into()) {
            if self.snap_kill(srv, id, hit) {
                self.scp173_sound(srv, id, SOUND_SNAP);
            }
        }
    }

    /// Scp173SnapAbility.TryHitTarget: the first SnapMask hit must be an enemy hitbox.
    fn snap_raycast(
        &self,
        srv: &Server,
        id: u32,
        camera: Vector<f32>,
        forward: Vector<f32>,
        moved: u32,
        moved_pos: Vector<f32>,
    ) -> Option<u32> {
        let mut nearest = SNAP_DISTANCE;
        let mut hit = None;
        for &other in self.movement.motors.keys() {
            if other == id {
                continue;
            }
            let center = if other == moved {
                moved_pos
            } else {
                Vector::from(srv.identity(other)?.position)
            };
            let Some(boxes) = self.hitboxes(other, center) else {
                continue;
            };
            if let Some((d, _)) = boxes.raycast(camera, forward, nearest) {
                nearest = d;
                hit = Some(other);
            }
        }
        let target = hit?;
        if self
            .layout
            .scene
            .obstructed(camera.into(), (camera + forward * nearest).into(), geometry::ATTACK)
        {
            return None;
        }
        let role = self.current_role(target)?.role;
        is_enemy(Team::Scps, role.team()).then_some(target)
    }

    /// Scp173TantrumAbility.ServerProcessCmd.
    fn tantrum_cmd(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let st = &self.movement.statues[&id];
        if !st.tantrum_cd.is_ready(now) || st.remaining_sustain_percent(now) > 0. || st.observed() {
            return;
        }
        let Some(position) = srv.identity(id).map(|i| Vector::from(i.position)) else {
            return;
        };
        let Some(floor) = self.ray_173(
            position,
            -Vector::y() * TANTRUM_RAY,
            geometry::DEFAULT_LAYER as u32,
        ) else {
            return;
        };
        let player = Player(id);
        if !allowed!(self, srv, Scp173PlacingTantrum { player }) {
            return;
        }
        self.movement
            .statues
            .get_mut(&id)
            .unwrap()
            .tantrum_cd
            .trigger(now, TANTRUM_COOLDOWN);
        self.sync_173(srv, id, TANTRUM, Recipients::Ready);
        let root = position - Vector::y() * floor.distance + Vector::y() * TANTRUM_HEIGHT;
        let Some(net) = self.spawn_tantrum(srv, root.into()) else {
            return;
        };
        self.register_tantrum_with_teslas(srv, id, net);
        tell!(self, srv, Scp173PlacedTantrum { player, hazard: Hazard(net) });
    }

    pub(crate) fn scp173_input(
        &mut self,
        srv: &mut Server,
        id: u32,
        class: &str,
        r: &mut NetworkReader<'_>,
    ) {
        if !self.movement.statues.contains_key(&id) {
            return;
        }
        match class {
            BREAKNECK => self.breakneck_cmd(srv, id),
            TELEPORT => self.teleport_cmd(srv, id, r),
            "Scp173SnapAbility" => self.snap_cmd(srv, id, r),
            TANTRUM => self.tantrum_cmd(srv, id),
            _ => {}
        }
    }

    /// FpcServerPositionDistributor.SendRole: every subroutine's current RPC.
    pub(super) fn disclose_173(&self, srv: &mut Server, id: u32, class: &str, to: Recipients) {
        self.sync_173(srv, id, class, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    fn statue(l: &Lobby, id: u32) -> &Statue {
        &l.world.movement.statues[&id]
    }

    #[test]
    fn blink_readiness_follows_sustain_and_cooldown() {
        let mut st = Statue::new(0., [0., 0., 7.3, 12.4, 5.]);
        assert_eq!((st.normal, st.fast, st.jump), (7.3, 12.4, 5.));
        assert!(!st.breakneck_cd.is_ready(39.9) && st.breakneck_cd.is_ready(40.));
        st.initial_stop = 10.;
        st.total_cooldown = 3.;
        st.end_sustain = -1.;
        assert!(!st.ability_ready(12.));
        assert!(st.ability_ready(13.));
        st.breakneck = Some(0.);
        assert!(st.ability_ready(11.5));
        assert_eq!(st.effective_blink_distance(), 8. * 1.8);
        st.end_sustain = 14.;
        assert_eq!(st.remaining_sustain_percent(13.), 0.5);
        assert!(!st.ability_ready(16.));
    }

    #[tokio::test]
    async fn observers_stop_movement_and_start_blink_cycle() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::Scp173);
        l.set_role(b, Role::ClassD);
        assert!(l.world.movement.statues.contains_key(&a));
        // Put the human two metres in front of the statue, looking at it.
        let pos = l.server.identity(a).unwrap().position;
        let human = [pos[0], pos[1], pos[2] + 2.];
        l.world.override_position(&mut l.server, b, human);
        l.world.movement.motors.get_mut(&b).unwrap().look = [32768, 32768];
        let yaw_to = |l: &Lobby| {
            let m = &l.world.movement.motors[&b];
            m.yaw(&l.world.layout)
        };
        // Find a horizontal look value that faces -Z.
        for h in (0..=u16::MAX).step_by(512) {
            l.world.movement.motors.get_mut(&b).unwrap().look[0] = h;
            if (yaw_to(&l) - 180.).abs() < 2. {
                break;
            }
        }
        l.drain();
        let ids = l.world.hub_ids();
        l.world.tick_173(&mut l.server, a, &ids);
        if !l.world.is_in_darkened_room(pos) {
            assert_eq!(statue(&l, a).current, 1);
            assert_eq!(statue(&l, a).end_sustain, -1.);
            assert_eq!(statue(&l, a).total_cooldown, 3.);
            assert_eq!(l.world.movement.motors[&a].speeds[2], 7.3);
            // After the 0.4 s grace period the statue is frozen.
            l.world.movement.statues.get_mut(&a).unwrap().moving_at -= 1.;
            l.world.tick_173(&mut l.server, a, &ids);
            assert_eq!(l.world.movement.motors[&a].speeds[2..5], [0., 0., 0.]);
            // A dead observer is dropped.
            l.set_role(b, Role::Spectator);
            l.world.tick_173(&mut l.server, a, &ids);
            assert_eq!(statue(&l, a).current, 0);
            assert!(statue(&l, a).end_sustain > 0.);
        }
        let outgoing = l.outgoing(a, crate::subroutines::MESSAGE);
        assert!(!outgoing.is_empty());
    }

    #[tokio::test]
    async fn plugins_forbid_and_redirect_blinks() {
        use crate::plugins::tests::Spy;
        use sl_plugin::events::{Scp173Teleported, Scp173Teleporting};
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let a = l.players[0];
        let spy = Spy::new(&mut l);
        l.plugin(|| sl_plugin::api::Player(a).spawn_as(Role::Scp173));
        let start = l.server.identity(a).unwrap().position;
        let blink = |l: &mut Lobby| {
            let st = l.world.movement.statues.get_mut(&a).unwrap();
            (st.initial_stop, st.end_sustain) = (-100., -1.);
            // Whichever way there is floor to stand on.
            let found = (0..16).find_map(|i| {
                let (x, z) = (i as f32 * std::f32::consts::TAU / 16.).sin_cos();
                l.world.try_blink(&mut l.server, a, Vector::new(x, -0.4, z).normalize(), 6.)
            });
            (found.is_some(), l.server.identity(a).unwrap().position)
        };
        spy.on(|e: &mut Scp173Teleporting| e.cancel());
        assert_eq!(blink(&mut l), (false, start));
        assert!(!spy.took::<Scp173Teleporting>().is_empty() && spy.took::<Scp173Teleported>().is_empty());
        spy.on(|_: &mut Scp173Teleporting| {});
        let (moved, there) = blink(&mut l);
        assert!(moved && there != start);
        assert_eq!(crate::plugins::point(spy.took::<Scp173Teleported>()[0].position), there);
        spy.on(move |e: &mut Scp173Teleporting| e.position = start.into());
        assert_eq!(blink(&mut l), (true, start));
    }

    #[tokio::test]
    async fn breakneck_toggles_with_minimum_duration_and_recharge() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::Scp173);
        let mut empty = NetworkReader::new(&[]);
        l.world.scp173_input(&mut l.server, a, BREAKNECK, &mut empty);
        assert!(statue(&l, a).breakneck.is_none(), "recharging after spawn");
        l.world.movement.statues.get_mut(&a).unwrap().breakneck_cd = AbilityCooldown::default();
        l.world.scp173_input(&mut l.server, a, BREAKNECK, &mut empty);
        assert!(statue(&l, a).breakneck.is_some());
        // Disabling needs at least one second of activity.
        l.world.scp173_input(&mut l.server, a, BREAKNECK, &mut empty);
        assert!(statue(&l, a).breakneck.is_some());
        let st = l.world.movement.statues.get_mut(&a).unwrap();
        st.breakneck = st.breakneck.map(|s| s - 1.);
        l.world.scp173_input(&mut l.server, a, BREAKNECK, &mut empty);
        let now = l.server.local_time();
        assert!(statue(&l, a).breakneck.is_none());
        assert!((statue(&l, a).breakneck_cd.next_use - now - 40.).abs() < 1e-6);
        let mut w = NetworkWriter::new();
        let s = l.world.snapshot(&l.server, a);
        l.world.write_173(a, BREAKNECK, s, &mut w);
        assert_eq!(w.as_slice().len(), 17);
        assert_eq!(w.as_slice()[0], 0);
    }

    #[tokio::test]
    async fn tantrum_requires_cooldown_and_spawns_hazard() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.set_role(a, Role::Scp173);
        let mut empty = NetworkReader::new(&[]);
        // Freshly spawned: no sustain window, not observed.
        l.world.scp173_input(&mut l.server, a, TANTRUM, &mut empty);
        let spawned = l.world.hazards.tantrums.len();
        if spawned == 1 {
            let now = l.server.local_time();
            assert!(!statue(&l, a).tantrum_cd.is_ready(now));
            l.world.scp173_input(&mut l.server, a, TANTRUM, &mut empty);
            assert_eq!(l.world.hazards.tantrums.len(), 1);
        }
        // During the sustain window the ability is rejected.
        let now = l.server.local_time();
        let st = l.world.movement.statues.get_mut(&a).unwrap();
        st.tantrum_cd = AbilityCooldown::default();
        st.end_sustain = now + 2.;
        l.world.scp173_input(&mut l.server, a, TANTRUM, &mut empty);
        assert_eq!(l.world.hazards.tantrums.len(), spawned);
    }

    #[tokio::test]
    async fn snap_kills_enemy_in_front_and_plays_sound() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::Scp173);
        l.set_role(b, Role::ClassD);
        let pos = l.server.identity(a).unwrap().position;
        let target = [pos[0], pos[1], pos[2] + 0.9];
        l.world.override_position(&mut l.server, b, target);
        let camera = l.world.camera(&l.server, a).unwrap();
        let hit = l
            .world
            .snap_raycast(&l.server, a, camera, Vector::z(), b, Vector::from(target));
        let blocked = l.world.layout.scene.obstructed(camera.into(), target, geometry::ATTACK);
        if !blocked {
            assert_eq!(hit, Some(b));
            assert!(l.world.snap_kill(&mut l.server, a, b));
            assert_eq!(l.world.current_role(b).unwrap().role, Role::Spectator);
        }
        // Allies are never hit.
        l.set_role(b, Role::Scp049);
        l.world.override_position(&mut l.server, b, target);
        assert_eq!(
            l.world
                .snap_raycast(&l.server, a, camera, Vector::z(), b, Vector::from(target)),
            None
        );
    }
}
