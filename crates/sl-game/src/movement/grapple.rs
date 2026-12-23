//! The local part of Scp953GrapplePhysicsSimulator: the Animator that poses a
//! grappled human, its Scp953GrapplePhysicsDragger and the HumanoidRigRemapper
//! that copies the pose to the victim's model and later to its ragdoll.
use super::animator::{self, Animator, Reach, Rig};
use crate::World;
use rapier3d::{na::UnitQuaternion, prelude::*};
use sl_core::Server;

type Pose = Isometry<f32>;

/// Scp953GrapplePhysicsAnimator.
const WALK_WEIGHT_SPEED: f32 = 12.;
const WALK_LAYER: usize = 1;
const IDLE_STATE: usize = 1;
/// Scp953GrapplePhysicsDragger.
const LATERAL_TIME: f32 = 0.03;
const ROTATION_TIME: f32 = 0.12;
const SNAP_DISTANCE_SQUARED: f32 = 9.;

fn rig() -> &'static Rig {
    animator::rig("GrapplePhysicsSimulator").unwrap()
}

/// Vector3.SmoothDamp without a speed limit.
fn smooth_damp(current: Vector<f32>, target: Vector<f32>, velocity: &mut Vector<f32>, time: f32, dt: f32) -> Vector<f32> {
    if dt <= 0. {
        return current;
    }
    let omega = 2. / time;
    let x = omega * dt;
    let decay = 1. / (1. + x + 0.48 * x * x + 0.235 * x * x * x);
    let change = current - target;
    let step = (*velocity + change * omega) * dt;
    *velocity = (*velocity - step * omega) * decay;
    let out = target + (change + step) * decay;
    if (target - current).dot(&(out - target)) > 0. {
        *velocity = Vector::zeros();
        return target;
    }
    out
}

pub(super) struct Physics {
    animator: Animator,
    /// Animator.transform.
    root: Pose,
    /// `_lastPose` is set, and `_lastAttachmentPose`.
    following: bool,
    attachment: Pose,
    lateral: Vector<f32>,
    angular: Vector<f32>,
    walk: f32,
    decision: u8,
    /// Every node of the rig in the world.
    frames: Vec<Pose>,
}
impl Default for Physics {
    fn default() -> Self {
        let animator = Animator::fresh(rig());
        let frames = animator.pose(None, Reach::default());
        Self {
            root: frames[rig().animator],
            animator,
            following: false,
            attachment: Pose::identity(),
            lateral: Vector::zeros(),
            angular: Vector::zeros(),
            walk: 0.,
            decision: 0,
            frames,
        }
    }
}
impl Physics {
    /// Scp953GrapplePhysicsDragger.UpdateMovement towards RootAttachmentPoint,
    /// or None while the SCP-953 is not fully revealed.
    fn follow(&mut self, attachment: Option<Pose>, dt: f32) {
        let Some(to) = attachment else {
            self.following = false;
            (self.lateral, self.angular) = (Vector::zeros(), Vector::zeros());
            return;
        };
        let last = std::mem::replace(&mut self.attachment, to);
        let moved = to.translation.vector - last.translation.vector;
        let snap = std::mem::replace(&mut self.following, true) && moved.norm_squared() > SNAP_DISTANCE_SQUARED;
        let (mut at, mut turn) = (self.root.translation.vector, self.root.rotation);
        if snap {
            let delta = to.rotation * last.rotation.inverse();
            at = to.translation.vector + delta * (at - last.translation.vector);
            turn = delta * turn;
            (self.lateral, self.angular) = (Vector::zeros(), Vector::zeros());
        }
        at.y = to.translation.vector.y;
        if !snap {
            at = smooth_damp(at, to.translation.vector, &mut self.lateral, LATERAL_TIME, dt);
            let left = (turn * to.rotation.inverse()).scaled_axis();
            let left = smooth_damp(left, Vector::zeros(), &mut self.angular, ROTATION_TIME, dt);
            turn = UnitQuaternion::from_scaled_axis(left) * to.rotation;
        }
        self.root = Pose::from_parts(at.into(), turn);
    }
    /// Scp953GrapplePhysicsAnimator.UpdateAnimations with the Animator of the
    /// SCP-953, its WalkLayerWeight and the time of its pounce layer.
    fn animate(&mut self, fox: &Animator, walk: f32, pounce: f32, dt: f32) {
        let target = if self.animator.playing(0).0 == IDLE_STATE { walk } else { 0. };
        self.walk += (target - self.walk).clamp(-dt * WALK_WEIGHT_SPEED, dt * WALK_WEIGHT_SPEED);
        self.animator.set_layer(WALK_LAYER, self.walk);
        for name in ["Forward", "Strafe"] {
            self.animator.set(name, fox.get(name));
        }
        self.animator.set("WalkCycle", fox.playing(0).1.fract());
        self.animator.set("IdleCycle", pounce.fract());
    }
    /// The Animator pass, which goes on after the victim is let go.
    fn update(&mut self, dt: f32) {
        self.animator.set("Decision", self.decision.into());
        self.animator.update(dt);
        let mut frames = self.animator.pose(None, Reach::default());
        let place = self.root * frames[rig().animator].inverse();
        frames.iter_mut().for_each(|f| *f = place * *f);
        self.frames = frames;
    }
}

impl World {
    /// Scp953GrapplePhysicsSimulator.HandIKPose of the victim an SCP-953 drags.
    pub(super) fn grapple_hand(&self, id: u32) -> Option<Pose> {
        let sim = self.movement.den.simulators.iter().find(|s| s.dragged() && s.attacker == id)?;
        Some(sim.physics.as_ref()?.frames[rig().settings.attach])
    }

    /// Update and LateUpdate of every simulator, after the model of its fox.
    pub(super) fn update_grapples(&mut self, srv: &Server, dt: f32) {
        for i in 0..self.movement.den.simulators.len() {
            let sim = &mut self.movement.den.simulators[i];
            let (fox, victim, dragged, alive) = (sim.attacker, sim.victim, sim.dragged(), sim.alive());
            let Some(mut physics) = sim.physics.take() else {
                continue;
            };
            if dragged {
                physics.decision = physics.decision.max(self.grapple_decision(fox));
                if let Some(body) = self.movement.bodies.get(&fox).filter(|b| b.is_fox()) {
                    let model = srv.identity(fox).and_then(|i| self.hitboxes(fox, i.position.into()));
                    let revealed = self.fox_revealed(fox);
                    let attachment = model.filter(|_| revealed).map(|m| m.place(&body.attachment()));
                    physics.follow(attachment, dt);
                    physics.animate(body.animator(), body.walk_weight(), body.pounce_time(), dt);
                }
            }
            physics.update(dt);
            if alive {
                // Scp953GrappleReceiverSubcontroller.UpdateGrapple.
                let model = srv.identity(victim).and_then(|i| self.hitboxes(victim, i.position.into()));
                if let (Some(model), Some(body)) = (model, self.movement.bodies.get_mut(&victim)) {
                    let moved: Vec<_> = physics.frames.iter().map(|f| model.unplace(f)).collect();
                    body.drag(rig(), &moved);
                }
            }
            self.movement.den.simulators[i].physics = Some(physics);
        }
    }

    /// The pose HumanoidRigRemapper gives a Rigidbody of the victim's ragdoll.
    pub(crate) fn grappled_piece(&self, simulator: usize, name: &str) -> Option<Pose> {
        let physics = self.movement.den.simulators[simulator].physics.as_ref()?;
        Some(physics.frames[*rig().settings.bodies.get(name)?])
    }
    /// Scp953GrapplePhysicsSimulator.DestroyPhysics.
    pub(crate) fn destroy_grapple(&mut self, simulator: usize) {
        self.movement.den.simulators[simulator].physics = None;
    }
}
