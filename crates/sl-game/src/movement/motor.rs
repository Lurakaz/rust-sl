//! FpcMotor server target validation, ground projection and capsule motion.
use super::{MovementModifiers, Role, Scp096State};
use crate::{
    layout::{
        geometry::{CollisionModifiers, Scene, Scratch},
        Layout, MotorSettings,
    },
    roles::SpawnPoint,
};
use rapier3d::prelude::*;

/// TimeManager.Maximum Allowed Timestep in globalgamemanagers.
pub(super) const MAX_FRAME_TIME: f32 = 1. / 3.;

pub(super) struct Motor {
    pub speeds: [f32; 5],
    speed_state: u8,
    active_time: f32,
    regen_time: f32,
    pub(super) settings: &'static MotorSettings,
    crouch: f32,
    role: Role,
    pub effects: MovementModifiers,
    pub(super) rage: super::scp096::Rage,
    pub(super) concussion: f32,
    pub(super) sinkhole: super::scp106::Sinkhole,
    pub(super) trace: super::combat::Trace,
    pub(super) bloodlust: super::scp049::Bloodlust,
    pub(super) corpse: super::scp049::CorpseAction,
    pub(super) drive: super::scp953::Drive,
    pub(super) cardiac: Option<super::scp049::Cardiac>,
    pub inventory_sprint_lock: bool,
    pub modifiers: MovementModifiers,
    immunity: f32,
    peak_fall: f32,
    pub landing_damage: Option<f32>,
    /// FpcMotor.Velocity: the last tick's displacement over its duration.
    pub velocity: [f32; 3],
    pub(super) gravity: [f32; 3],
    pub(super) scale: [f32; 3],
    pub reported: SpawnPoint,
    pub look: [u16; 2],
    pub state: u8,
    pub jump: bool,
    pub grounded: bool,
    vertical: f32,
    pub(super) scratch: Scratch,
    correction: f32,
    pub locked: bool,
    pub noclip: bool,
    recent_noclip: f32,
    grace_age: f32,
    pub has_report: bool,
    pub fresh: bool,
    violation: f32,
}

impl Motor {
    pub fn new(settings: &'static MotorSettings, role: Role, target: SpawnPoint) -> Self {
        Self {
            speeds: settings.speeds,
            speed_state: 2,
            active_time: 0.,
            regen_time: 0.,
            settings,
            role,
            effects: MovementModifiers::default(),
            rage: Default::default(),
            concussion: 0.,
            sinkhole: Default::default(),
            trace: Default::default(),
            bloodlust: super::scp049::Bloodlust::spawn(),
            corpse: Default::default(),
            drive: Default::default(),
            cardiac: None,
            inventory_sprint_lock: false,
            modifiers: MovementModifiers::default(),
            crouch: 0.,
            immunity: settings.fall.immunity_time,
            peak_fall: 0.,
            landing_damage: None,
            reported: target,
            look: [target.horizontal(), 32768],
            velocity: [0.; 3],
            gravity: [0., -19.6, 0.],
            scale: [1.; 3],
            state: 2,
            jump: false,
            grounded: true,
            vertical: 0.,
            scratch: Scratch::default(),
            correction: 0.4,
            locked: false,
            noclip: false,
            recent_noclip: 0.,
            grace_age: 2.,
            has_report: false,
            fresh: false,
            violation: 0.,
        }
    }
    /// Scp3114MovementModule changes only walk/sprint speed when stealing a role.
    pub(super) fn apply_disguise(&mut self, disguise: Option<Role>) {
        if self.role == Role::Scp953 {
            if self.drive.usage > 0. {
                self.modifiers.usage *= self.drive.usage;
            }
            if self.drive.no_jump {
                self.modifiers.jump = 0.;
            }
        }
        if self.role != Role::Scp3114 {
            return;
        }
        if disguise.is_none() {
            self.modifiers.usage *= 1.8;
        }
        let source = disguise.filter(|role| role.is_human()).unwrap_or(self.role);
        if let Some(settings) = crate::layout::settings(source) {
            self.speeds[2..4].copy_from_slice(&settings.speeds[2..4]);
        }
    }
    /// FpcStateProcessor stamina use and regeneration on the hub's StaminaStat.
    pub fn update_stamina(
        &mut self,
        config: &sl_config::GameConfig,
        dt: f32,
        stamina: &mut f32,
    ) -> bool {
        let (usage, cooldown, regen, ramp) = if self.role == Role::Scp939 {
            (0.09, 5., 0.1, 0.1)
        } else if (super::scp(self.role) && !matches!(self.role, Role::Scp3114 | Role::Scp953))
            || super::visibility::flamingo(self.role)
            || config.stamina_balance_use == 0.
        {
            return false;
        } else {
            (
                config.stamina_balance_use,
                config.stamina_balance_regen_cd,
                0.126 * config.stamina_balance_regen_speed,
                3.11,
            )
        };
        let encode = |value: f32| (value * 255.).round_ties_even() as u8;
        let prev = encode(*stamina);
        self.active_time += dt;
        self.regen_time += dt;
        if self.state == 3 && *stamina > 0. && !self.modifiers.sprint_disabled {
            if self.active_time > config.stamina_balance_immunity {
                *stamina = (*stamina - dt * usage * self.modifiers.usage).clamp(0., 1.);
            }
            self.regen_time = 0.;
        } else {
            if self.state == 3 {
                self.state = 2;
            }
            // Cubic Hermite interpolation between the last two regeneration keys.
            let t = ((self.regen_time - cooldown) / ramp).clamp(0., 1.);
            let rate = regen * t * t * (3. - 2. * t) + ramp * 0.00926 * t * t * (t - 1.);
            *stamina = (*stamina + dt * rate * self.modifiers.regen).clamp(0., 1.);
        }
        let next = encode(*stamina);
        next != prev
    }
    pub fn yaw(&self, layout: &Layout) -> f32 {
        layout.world_yaw(self.reported.waypoint, f32::from(self.look[0]) * 360. / 65535.)
    }
    fn controller(&self) -> [f32; 6] {
        let [height, radius, slope, step, skin, min_move] = self.settings.controller();
        let [x, y, z] = self.scale.map(f32::abs);
        let lateral = x.max(z).max(0.0001);
        let radius = radius * lateral;
        [
            (height * y).max(2. * radius),
            radius,
            slope,
            step * y,
            skin * lateral,
            min_move,
        ]
    }
    /// PlayerRoleBase.ActiveTime.
    pub(super) fn active_time(&self) -> f32 {
        self.active_time
    }
    #[cfg(test)]
    pub(super) fn age(&mut self, seconds: f32, grounded: bool) {
        self.active_time = seconds;
        self.grounded = grounded;
    }
    pub(super) fn body(&self) -> (f32, f32) {
        let [height, radius, ..] = self.controller();
        let height = height * (1. - self.crouch * (1. - self.settings.crouch));
        ((height * 0.5).max(radius), radius)
    }
    pub(super) fn camera_height(&self) -> f32 {
        let standing = self.controller()[0];
        2. * self.body().0 - standing * 0.5 - self.settings.camera_offset * self.scale[1]
    }
    pub(super) fn ability_locked(&self) -> bool {
        // Scp096TryNotToCryAbility registers itself as an FpcMotor movement lock.
        let crying =
            self.role == Role::Scp096 && self.modifiers.scp096 == Scp096State::TryingNotToCry;
        self.sinkhole.animating() || self.corpse.active() || crying
    }
    pub fn advance(
        &mut self,
        layout: &Layout,
        pos: &mut [f32; 3],
        dt: f32,
        id: u32,
    ) -> Option<(SpawnPoint, &'static str)> {
        let fresh = std::mem::take(&mut self.fresh);
        let target = layout
            .absolute(self.reported.waypoint, self.reported.relative)
            .unwrap_or(*pos);
        // Stopwatch-based cooldowns use real time. Unity caps Time.deltaTime
        // at TimeManager.Maximum Allowed Timestep even on an overloaded frame.
        self.correction -= dt;
        self.grace_age += dt;
        self.recent_noclip -= dt;
        let dt = dt.min(MAX_FRAME_TIME);
        let locked = self.locked || self.ability_locked();
        if locked && self.grace_age > 1. {
            self.grace_age = 0.;
        }
        let locked = locked && self.grace_age > 0.1;
        if self.noclip {
            self.recent_noclip = 2.5;
            self.immunity = self.settings.fall.immunity_time;
            self.vertical = 0.;
            let [height, radius, ..] = self.controller();
            self.update_height(&layout.scene, *pos, height, radius, dt);
            if self.state != 0 {
                self.speed_state = self.state;
            }
            let t = if (Vector::from(target) - Vector::from(*pos)).norm_squared() > 25. {
                1.
            } else {
                (16. * dt).min(1.)
            };
            *pos = Vector::from(*pos).lerp(&target.into(), t).into();
            self.violation = 0.;
            return None;
        }
        if self.recent_noclip > 0. {
            // DesiredMove resynchronizes the transform and returns zero
            // horizontal drive. Grounding and gravity still run in Move.
            *pos = target;
            if !layout.scene.colliders.is_empty() {
                self.step(&layout.scene, pos, target, dt);
            }
            self.violation = 0.;
            return None;
        }
        let before = *pos;
        let mut destination = if locked { before } else { target };
        let charging = self.role == Role::Scp096 && self.modifiers.scp096 == Scp096State::Charging;
        if charging && !locked {
            let (sin, cos) = self.yaw(layout).to_radians().sin_cos();
            destination = [pos[0] + sin, pos[1], pos[2] + cos];
        }
        let rejected = self.step(&layout.scene, pos, destination, dt);

        // DesiredMove validates before Move, so a correction during a fall
        // refers to the pre-move pose. Movement locks bypass the cooldown.
        let reason = if locked && (Vector::from(target) - Vector::from(before)).norm() >= 0.1 {
            Some("movement_lock")
        } else if self.has_report && self.grounded && pos[1] - target[1] > self.controller()[0] {
            // FpcMotor.DesiredMove skips vertical validation for stationary
            // reports. A client below our supporting floor needs a correction
            // even if packets arrive less often than simulation ticks.
            Some("below_floor")
        } else if self.has_report {
            rejected
        } else {
            None
        };
        if let Some(reason) = reason {
            tracing::debug!(target: "fpc", id, reason, ?before, ?target, waypoint = self.reported.waypoint,
                cooldown = self.correction, "position rejected");
            if locked || self.correction < 0. {
                let point = layout.relative(before, self.yaw(layout))?;
                self.override_position(point);
                return Some((point, reason));
            }
        }

        // Additional server safeguard for repeated through-wall/unsupported
        // reports. A held destination during a transport stall is one sample,
        // not a stream of new violations.
        let error = Vector::from(target) - Vector::from(*pos);
        let stalled = (pos[0] - before[0]).hypot(pos[2] - before[2]) < 0.001;
        let blocked = stalled && error.x.hypot(error.z) > 0.5;
        let unsupported = self.grounded && error.y.abs() > self.controller()[0];
        if fresh && !charging && !locked && (blocked || unsupported) {
            self.violation += dt;
        } else {
            self.violation = 0.;
        }
        if self.violation >= 0.4 && self.correction < 0. {
            let reason = if blocked { "blocked" } else { "unsupported" };
            tracing::debug!(target: "fpc", id, reason, ?target, ?pos, "position rejected");
            let point = layout.relative(*pos, self.yaw(layout))?;
            self.override_position(point);
            return Some((point, reason));
        }
        None
    }
    /// ServerOverridePosition resets the correction timer but does not grant fall immunity.
    pub(super) fn override_position(&mut self, mut point: SpawnPoint) {
        self.violation = 0.;
        self.correction = 0.4;
        self.has_report = false;
        self.fresh = false;
        point.relative = point.relative.map(|v| (v * 256.) as i16 as f32 / 256.);
        self.reported = point;
        self.look[0] = point.horizontal();
    }
    fn update_height(
        &mut self,
        scene: &Scene,
        pos: [f32; 3],
        height: f32,
        radius: f32,
        dt: f32,
    ) -> f32 {
        let ratio = self.settings.crouch;
        if ratio >= 1. {
            return height;
        }
        let c = self.crouch;
        if self.state == 0 {
            let smooth = c * c * (3. - 2. * c);
            self.crouch = (c + dt * (4.5 - 3.7 * smooth)).min(1.);
        } else if c > 0. {
            let speed = 5. - 4.6 * (2. * c - 1.).abs();
            let base = Vector::from(pos) - Vector::y() * (height / 2. - radius);
            let clearance = self
                .scratch
                .sweep(scene, &Ball::new(radius), base, Vector::y() * height, 0.)
                .map_or(height, |hit| hit.fraction * height + radius);
            let minimum = ((height - clearance) / (height * (1. - ratio))).clamp(0., 1.);
            self.crouch = (c - speed * dt).max(minimum);
        }
        (height * (1. - self.crouch * (1. - ratio))).max(2. * radius)
    }
    pub(super) fn jump_speed(&self) -> f32 {
        if self.role == Role::Scp096
            && matches!(
                self.modifiers.scp096,
                Scp096State::Charging | Scp096State::Enraged
            )
        {
            return self.settings.jump_rage.unwrap_or(self.speeds[4]);
        }
        self.speeds[4]
    }
    pub fn jumping(&self) -> bool {
        !self.grounded && self.vertical > 0.
    }
    pub fn speed(&self) -> f32 {
        if self.drive.triggered {
            return self.drive.forward;
        }
        let m = self.modifiers;
        let base = if self.role == Role::Scp096 {
            match m.scp096 {
                Scp096State::Charging => 18.5,
                Scp096State::Distressed | Scp096State::Calming => 3.3,
                Scp096State::Enraged => 7.5,
                Scp096State::Calm | Scp096State::PryingGate | Scp096State::TryingNotToCry => 4.2,
            }
        } else if self.speed_state == 3 {
            self.speeds[3] * m.sprint
        } else {
            self.speeds[self.speed_state as usize]
        };
        ((base + (self.speeds[0] - base) * self.crouch) * m.speed)
            .abs()
            .min(m.limit)
    }
    /// FpcMotor.GetFrameMove before collisions: MoveDirection over `dt`,
    /// limited horizontally by the received position.
    pub(super) fn frame_move(&self, layout: &Layout, pos: [f32; 3], dt: f32) -> Vector<f32> {
        let target = layout
            .absolute(self.reported.waypoint, self.reported.relative)
            .unwrap_or(pos);
        let flat = vector![target[0] - pos[0], 0., target[2] - pos[2]];
        let mut motion = flat.cap_magnitude(self.speed() * dt);
        motion.y = self.vertical * dt;
        motion
    }
    pub(super) fn force_jump(&mut self, layout: &Layout, pos: &mut [f32; 3], force: f32, dt: f32) {
        let target = layout
            .absolute(self.reported.waypoint, self.reported.relative)
            .unwrap_or(*pos);
        self.vertical = force * self.modifiers.jump;
        self.grounded = false;
        let before = *pos;
        self.step(&layout.scene, pos, target, dt);
        self.velocity = std::array::from_fn(|i| (pos[i] - before[i]) / dt);
    }
    /// Returns whether FpcMotor.DesiredMove rejected this target.
    fn step(
        &mut self,
        scene: &Scene,
        pos: &mut [f32; 3],
        target: [f32; 3],
        dt: f32,
    ) -> Option<&'static str> {
        let [standing, radius, slope, step, skin, min_move] = self.controller();
        self.immunity -= dt;
        if self.grounded {
            let f = &self.settings.fall;
            let excess = std::mem::take(&mut self.peak_fall) - f.min_velocity;
            if excess > 0. && self.immunity <= 0. && f.enabled != 0 {
                let damage =
                    (excess.powf(f.power) * f.multiplier + f.absolute).clamp(0., f.max_damage);
                self.landing_damage = Some(damage);
            }
        }
        let height = self.update_height(scene, *pos, standing, radius, dt);
        let center_offset = Vector::y() * ((standing - height) * 0.5);
        let speed = self.speed();
        if self.state != 0 {
            self.speed_state = self.state;
        }
        let jump_speed = self.jump_speed();
        let delta = Vector::from(target) - Vector::from(*pos);
        let distance = delta.x.hypot(delta.z);
        let mut motion = Vector::zeros();
        let rejected = if distance < 0.03 {
            None
        } else if distance - 0.5 >= speed {
            Some("horizontal_limit")
        } else if delta.y.abs() >= jump_speed.max(self.vertical.abs()) {
            Some("vertical_limit")
        } else {
            None
        };
        if distance >= 0.03 && rejected.is_none() {
            let mut dir = vector![delta.x, 0., delta.z];
            if let Some(hit) = self.scratch.sweep(
                scene,
                &Ball::new(radius),
                Vector::from(*pos),
                -Vector::y() * height * 0.5,
                0.,
            ) {
                dir -= hit.normal * dir.dot(&hit.normal);
            }
            motion = dir.try_normalize(1e-5).unwrap_or_default() * (speed * dt);
        }
        // Scp953Motor.UpdateGrounded: WantsToPounce replaces the jump and
        // charging swallows it.
        let pounce = self.grounded && self.drive.ready && (self.drive.requested || self.jump);
        if pounce {
            self.drive.triggered = true;
            self.drive.fired = true;
            self.drive.ready = false;
            self.jump = false;
            self.aim_pounce();
        } else if self.grounded && self.drive.charge > 0. {
            self.jump = false;
        }
        let jump_speed = if pounce { self.drive.jump } else { jump_speed };
        let requested =
            pounce || self.grounded && self.modifiers.jump > 0. && std::mem::take(&mut self.jump);
        let sticking = self.grounded && (!requested || jump_speed <= 0.);
        if self.grounded {
            self.vertical = if pounce {
                jump_speed
            } else if requested {
                jump_speed * self.modifiers.jump
            } else {
                -10.
            };
        }
        // Scp953Motor.UpdateFloating pulls a fully charged fox down.
        if !self.grounded && self.drive.charge == 1. && !self.drive.triggered {
            self.vertical = self.vertical.min(-self.drive.jump);
        }
        // UpdateFloating integrates gravity in two half steps around Move.
        // Metal.UpdateGravity quadruples it while falling.
        let metal = if self.modifiers.metal && self.vertical < 0. { 4. } else { 1. };
        let half = Vector::from(self.gravity) * metal * if sticking { 0. } else { 0.5 * dt };
        motion.y = (self.vertical + half.y) * dt;
        self.vertical += 2. * half.y;
        // GetFrameMove also clamps horizontal gravity to the reported position.
        for axis in [0, 2] {
            let limit = delta[axis].abs();
            motion[axis] = (motion[axis] + half[axis] * dt).clamp(-limit, limit);
        }
        let filters = CollisionModifiers {
            scp: super::scp(self.role) || super::visibility::flamingo(self.role),
            phase: self.role == Role::Scp106 || self.drive.phase || self.modifiers.ghostly || self.modifiers.ghost_candy,
        };
        self.sinkhole.obstacle = self.scratch.process_colliders(
            scene,
            Vector::from(*pos),
            Capsule::new_y(height / 2., radius + skin),
            motion,
            filters,
        );
        if motion.norm_squared() < min_move * min_move {
            self.scratch.restore_colliders();
            return rejected;
        }
        let extra = (delta.y * 1.6).clamp(0., 0.35 * jump_speed);
        let max_step = (step + extra).min(standing);
        let walkable = slope.to_radians().cos();
        // PhysX sweeps the full controller plus its skin. The transform stays
        // at half standing height + skin above a flat floor, even when crouching.
        let capsule = Capsule::new_y(height / 2. - radius, radius);
        let mut center = Vector::from(*pos) - center_offset;
        let grounded = if let Some((resolved, flags)) = scene.move_capsule(
            &sl_physics::CapsuleMove {
                center,
                motion,
                radius,
                height,
                skin,
                step: max_step,
                slope,
                min_move,
                dt,
            },
            filters,
        ) {
            center = resolved;
            flags & 4 != 0 // PxControllerCollisionFlag::eCOLLISION_DOWN
        } else {
            // Resolve one combined Move. A downward contact consumes the ground
            // force before projecting the remaining drive onto the walkable plane.
            let mut grounded = false;
            let mut stepped = false;
            for _ in 0..6 {
                if motion.norm_squared() < min_move * min_move {
                    break;
                }
                let Some(hit) = self.scratch.sweep(scene, &capsule, center, motion, skin) else {
                    center += motion;
                    break;
                };
                center += motion * hit.fraction + hit.normal * hit.recovery;
                motion *= 1. - hit.fraction;
                let n = hit.normal;
                if n.y >= walkable && motion.y <= 0. {
                    grounded = true;
                }
                let lateral = vector![motion.x, 0., motion.z];
                if sticking
                    && !stepped
                    && n.y < walkable
                    && lateral.norm_squared() > min_move * min_move
                {
                    let lift = Vector::y() * max_step;
                    let probe = lateral.normalize() * (radius + skin);
                    if self
                        .scratch
                        .sweep(scene, &capsule, center, lift, skin)
                        .is_none()
                        && self
                            .scratch
                            .sweep(scene, &capsule, center + lift, probe, skin)
                            .is_none()
                        && self
                            .scratch
                            .sweep(scene, &capsule, center + lift + probe, -lift, skin)
                            .is_some_and(|h| h.normal.y >= walkable)
                    {
                        center += lift;
                        motion = lateral - lift;
                        stepped = true;
                        continue;
                    }
                }
                if n.y >= walkable && motion.y <= 0. {
                    motion.y = -lateral.dot(&n) / n.y;
                } else if n.y > 0. && n.y < walkable {
                    let wall = vector![n.x, 0., n.z].normalize();
                    motion -= wall * motion.dot(&wall).min(0.);
                    motion.y = motion.y.max(0.);
                } else {
                    motion -= n * motion.dot(&n).min(0.);
                }
                center += n * 0.0001;
            }
            if sticking && !grounded {
                let down = -Vector::y() * skin;
                if let Some(h) = self.scratch.sweep(scene, &capsule, center, down, skin) {
                    grounded = h.normal.y >= walkable;
                    center += down * h.fraction + h.normal * h.recovery;
                }
            }
            grounded
        };
        self.scratch.restore_colliders();
        self.grounded = grounded;
        *pos = (center + center_offset).into();
        if !sticking {
            self.peak_fall = self.peak_fall.max(-self.vertical);
        }
        if sticking && !self.grounded {
            self.vertical = 0.;
        }
        rejected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::settings, roles::RoleTypeId};
    fn human() -> Motor {
        Motor::new(
            settings(RoleTypeId::ClassD).unwrap(),
            Role::ClassD,
            SpawnPoint::default(),
        )
    }
    fn scene(boxes: &[([f32; 3], [f32; 3], f32)]) -> Scene {
        let mut scene = Scene::default();
        for &(p, [a, b, c], angle) in boxes {
            scene.colliders.insert(
                ColliderBuilder::cuboid(a, b, c)
                    .translation(p.into())
                    .rotation(Vector::z() * angle.to_radians())
                    .user_data(2),
            );
        }
        scene.queries.update(&scene.colliders);
        scene
    }
    #[test]
    fn lock_grace_and_recent_noclip() {
        let map = Layout::generate(1);
        let mut pos = map.absolute(32, [0.; 3]).unwrap();
        let mut m = human();
        m.reported.waypoint = 32;
        m.locked = true;
        for i in 1..=4 {
            m.reported.relative[0] += 0.15;
            m.has_report = true;
            assert_eq!(m.advance(&map, &mut pos, 0.05, 1).is_some(), i == 4);
        }
        m.noclip = true;
        m.reported.relative[0] = 50.;
        assert!(m.advance(&map, &mut pos, 0.05, 1).is_none());
        m.noclip = false;
        m.has_report = true;
        m.reported.relative[0] = 70.;
        assert!(m.advance(&map, &mut pos, 0.05, 1).is_none());
        assert_eq!(pos, map.absolute(32, m.reported.relative).unwrap());
    }
    #[test]
    fn inventory_effects_and_role_speeds() {
        let mut m = human();
        let inv = crate::state::Inventory {
            movement: 1.5,
            sprint: 1.1,
            limit: 12.,
            stamina: 2.,
            ..Default::default()
        };
        m.speed_state = 3;
        m.modifiers = MovementModifiers {
            speed: 0.5,
            ..Default::default()
        }
        .inventory(&inv);
        assert!((m.speed() - m.speeds[3] * 1.1 * 0.75).abs() < 1e-5);
        m.modifiers.sprint_disabled = true;
        m.state = 3;
        m.update_stamina(&Default::default(), 4., &mut 1.);
        assert_eq!(m.state, 2);
        let mut m = Motor::new(
            settings(Role::Scp096).unwrap(),
            Role::Scp096,
            Default::default(),
        );
        m.modifiers.scp096 = Scp096State::Charging;
        assert_eq!(m.speed(), 18.5);
        m.modifiers.limit = 10.;
        assert_eq!(m.speed(), 10.);
    }
    #[test]
    fn disguise_changes_skeleton_sprint_and_stamina_but_preserves_other_modifiers() {
        for (role, disguise, expected) in [
            (Role::Scp3114, None, 0.82),
            (Role::Scp3114, Some(Role::ClassD), 0.9),
            (Role::Scp953, Some(Role::ClassD), 0.9),
            (Role::Scp049, None, 1.),
        ] {
            let mut motor = Motor::new(settings(role).unwrap(), role, Default::default());
            let config = sl_config::GameConfig::default();
            let mut stamina = 1.;
            motor.state = 3;
            motor.modifiers.usage = 2.;
            motor.apply_disguise(disguise);
            motor.update_stamina(&config, 3., &mut stamina);
            motor.update_stamina(&config, 1., &mut stamina);
            assert!((stamina - expected).abs() < 1e-6, "{role:?} {stamina}");
            if role == Role::Scp3114 {
                let source = settings(disguise.unwrap_or(role)).unwrap();
                assert_eq!(motor.speeds[2..4], source.speeds[2..4]);
                motor.apply_disguise(None);
                assert_eq!(motor.speeds, settings(role).unwrap().speeds);
            }
        }
    }
    #[test]
    fn sprint_exhaustion_and_regeneration() {
        let config = sl_config::GameConfig::default();
        let mut motor = human();
        motor.state = 3;
        let mut stamina = 1.;
        assert!(!motor.update_stamina(&config, 3., &mut stamina));
        for _ in 0..21 {
            motor.update_stamina(&config, 1., &mut stamina);
        }
        assert_eq!(motor.state, 2);
        assert_eq!(stamina, 0.);
        assert!(motor.update_stamina(&config, 1., &mut stamina));
    }
    #[test]
    fn pro_builder_floors_support_players_in_all_939_variants() {
        for key in [419181, 419554, 421455] {
            let room = Scene::room(key, [0.; 3]);
            let mut motor = human();
            let mut pos = [0., 2., 0.];
            for _ in 0..60 {
                motor.step(&room, &mut pos, [0.; 3], 1. / 60.);
            }
            assert!(motor.grounded && pos[1] > 0., "{key} {pos:?}");
        }
    }

    #[test]
    fn stationary_below_floor_report_is_corrected_between_packets() {
        let mut map = Layout::generate(1);
        map.build_scene();
        let mut rng = crate::unity_random::UnityRandom::seed(1);
        let (mut pos, point) = map.spawn_with(Role::Scp939, &mut rng).unwrap();
        let mut motor = Motor::new(settings(Role::Scp939).unwrap(), Role::Scp939, point);
        for _ in 0..40 {
            motor.advance(&map, &mut pos, 1. / 60., 1);
        }
        motor.reported.relative[1] -= 5.;
        motor.has_report = true;
        let (_, reason) = motor.advance(&map, &mut pos, 1. / 60., 1).unwrap();
        assert_eq!(reason, "below_floor");
    }

    #[test]
    fn placed_room_floors_support_role_spawns() {
        use RoleTypeId::*;
        let mut map = Layout::generate(1);
        let mut rng = crate::unity_random::UnityRandom::seed(1);
        map.build_scene();
        for role in [
            ClassD,
            Scientist,
            FacilityGuard,
            Scp173,
            Scp049,
            Scp096,
            Scp939,
            Scp106,
            Scp953,
        ] {
            let (mut pos, point) = map.spawn_with(role, &mut rng).unwrap();
            let start = pos;
            let mut motor = Motor::new(settings(role).unwrap(), role, point);
            for _ in 0..30 {
                motor.advance(&map, &mut pos, 1. / 60., 1);
            }
            // Probe the floor independently of the standing capsule. Spawn
            // bounds already contain transform positions, including on HCZ's
            // lower levels. The solver must also recover initial overlap.
            let floor = Scratch::default()
                .sweep(
                    &map.scene,
                    &Ball::new(0.08),
                    start.into(),
                    -Vector::y() * 3.,
                    0.,
                )
                .unwrap();
            let floor_y = start[1] - floor.fraction * 3. - 0.08;
            let [height, _, _, _, skin, _] = motor.controller();
            let expected = floor_y + height * 0.5 + skin;
            assert!(
                (pos[1] - expected).abs() < 0.005,
                "{role:?}: {pos:?} vs {expected}"
            );
            assert!(
                motor.grounded && (pos[1] - start[1]).abs() < 1.,
                "{role:?} {start:?} -> {pos:?}"
            );
        }
    }
    #[test]
    fn grounded_transform_includes_skin_and_jump_uses_two_gravity_half_steps() {
        let scene = scene(&[([0., -0.5, 0.], [4., 0.5, 4.], 0.)]);
        let mut m = human();
        let mut pos = [0., 0.91, 0.];
        let dt = 0.05;
        m.step(&scene, &mut pos, [0., 0.91, 0.], dt);
        assert!((pos[1] - 0.96).abs() < 0.001);
        let ground = pos[1];
        m.jump = true;
        for i in 1..=5 {
            let t = i as f32 * dt;
            let target = [0., ground + 4.9 * t - 9.8 * t * t, 0.];
            m.step(&scene, &mut pos, target, dt);
            assert!(!m.grounded);
            assert!((pos[1] - target[1]).abs() < 0.001);
        }
    }

    #[test]
    fn hard_landings_respect_spawn_immunity() {
        let scene = scene(&[([0., -0.5, 0.], [4., 0.5, 4.], 0.)]);
        for (height, immune) in [(7., true), (7., false), (14., false)] {
            let mut motor = human();
            motor.grounded = false;
            if !immune {
                motor.immunity = 0.;
            }
            let mut pos = [0., height + 0.9, 0.];
            for _ in 0..100 {
                motor.step(&scene, &mut pos, [0., 0.9, 0.], 1. / 60.);
            }
            assert!(motor.grounded);
            if immune {
                assert_eq!(motor.landing_damage, None);
            } else if height < 10. {
                assert!(motor.landing_damage.is_some_and(|h| h > 0. && h < 100.));
            } else {
                assert!(motor.landing_damage.unwrap() >= 100.);
            }
        }
    }
    #[test]
    fn stairs_and_wall() {
        let scene = scene(&[
            ([0., -0.5, 0.], [8., 0.5, 3.], 0.),
            ([1., 0.09, 0.], [0.5, 0.09, 2.], 0.),
            ([2.5, 0.18, 0.], [1., 0.18, 2.], 0.),
            ([3., 1., 0.], [0.1, 2., 2.], 0.),
        ]);
        let mut motor = human();
        let mut pos = [0., 0.9, 0.];
        for _ in 0..65 {
            motor.step(&scene, &mut pos, [4., 0.9, 0.], 1. / 60.);
        }
        assert!(
            (2.45..2.50).contains(&pos[0]) && (pos[1] - 1.32).abs() < 0.02,
            "{pos:?}"
        );
        assert!(motor.grounded);
    }
    #[test]
    fn slope_limit_and_drop() {
        for (angle, climb) in [(25f32, true), (60., false)] {
            let scene = scene(&[
                ([-3., -0.5, 0.], [3., 0.5, 3.], 0.),
                (
                    [0., -0.1 / angle.to_radians().cos(), 0.],
                    [4., 0.1, 3.],
                    angle,
                ),
            ]);
            let mut motor = human();
            let mut pos = [-0.6, 0.9, 0.];
            for _ in 0..48 {
                motor.step(&scene, &mut pos, [3., 0.9, 0.], 1. / 60.);
            }
            assert_eq!(pos[0] > 1. && pos[1] > 1.35, climb, "{pos:?}");
        }
        let scene = scene(&[
            ([-2., -0.5, 0.], [2., 0.5, 3.], 0.),
            ([0., -4.5, 0.], [6., 0.5, 3.], 0.),
        ]);
        let mut motor = human();
        let mut pos = [-0.6, 0.9, 0.];
        for _ in 0..25 {
            motor.step(&scene, &mut pos, [2., 0.9, 0.], 1. / 60.);
        }
        assert!(!motor.grounded && pos[1] < 0.8, "{pos:?}");
        for _ in 0..56 {
            motor.step(&scene, &mut pos, [2., 0.9, 0.], 1. / 60.);
        }
        assert!(motor.grounded && (pos[1] + 3.04).abs() < 0.01, "{pos:?}");
    }
}
