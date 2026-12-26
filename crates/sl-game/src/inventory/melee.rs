//! MeleeAutoSync: the shared hit detection of the Jailbird and SCP-1509.
use super::World;
use crate::{
    damage::DamageHandler,
    layout::geometry::{ATTACK, VISION},
    movement::Melee,
    roles::is_enemy,
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::NetworkReader;

/// MeleeAutoSync.HitregRadius, HitregOffset and MaxDotProduct.
const RADIUS: f32 = 1.1;
const OFFSET: f32 = 0.8;
const MAX_DOT: f32 = 0.05;

/// MeleeAutoSync.HitResult.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum HitResult {
    HitPlayer,
    HitWall,
    Missed,
}

/// Outcome of ServerAttack plus the `_playAudio` of the last ApplyDamage.
pub(super) struct Swing {
    pub result: HitResult,
    pub play_audio: Option<bool>,
    pub damaged: Vec<u32>,
    /// Damaged BreakableGlass instances.
    pub windows: usize,
}

impl World {
    /// MeleeAutoSync.ServerAttack; `handler` builds the damage from (direction, primary).
    pub(super) fn melee_attack(
        &mut self,
        srv: &mut Server,
        id: u32,
        reader: Option<&mut NetworkReader<'_>>,
        handler: impl Fn([f32; 3], bool) -> DamageHandler,
    ) -> Swing {
        let mut swing = Swing { result: HitResult::Missed, play_audio: None, damaged: Vec::new(), windows: 0 };
        let Some((camera, rotation)) = self.camera_pose(srv, id) else {
            return swing;
        };
        let attack = match reader {
            Some(r) => {
                let Some(m) = r.read_u8().ok().and_then(|wp| self.read_counted_melee(srv, id, r, wp)) else {
                    return swing;
                };
                m
            }
            None => Melee::from_pose(camera, rotation),
        };
        let Some(team) = self.current_role(id).map(|r| r.role.team()) else {
            return swing;
        };
        let mut detected = Vec::new();
        for other in self.hub_ids() {
            if other == id
                || !self.current_role(other).is_some_and(|r| {
                    r.role.is_alive() && (self.auth.config.friendly_fire || is_enemy(team, r.role.team()))
                })
            {
                continue;
            }
            let Some(center) = attack.center(srv, other) else {
                continue;
            };
            let Some(boxes) = self.hitboxes(other, center) else {
                continue;
            };
            let clear = |to: Vector<f32>| {
                !self.layout.scene.obstructed(attack.camera.into(), to.into(), ATTACK)
            };
            // DetectDestructibles keeps the first valid hitbox of each net id.
            let hit = boxes
                .overlap_sphere(attack.camera + attack.rotation * Vector::z() * OFFSET, RADIUS)
                .into_iter()
                .find(|&i| attack.dot(boxes.center(i)) > MAX_DOT && clear(boxes.center(i)));
            if let Some(i) = hit.filter(|_| clear(center)) {
                if let Some(score) = attack.order(self, srv, other) {
                    detected.push((score, other, boxes.center(i), boxes.kind(i)));
                }
            }
        }
        // BreakableGlass uses BreakableLinecastMask, once per net id.
        let mut panes = self
            .layout
            .scene
            .glass_in_sphere(attack.camera + attack.rotation * Vector::z() * OFFSET, RADIUS);
        panes.retain(|p| {
            attack.dot(p.center) > MAX_DOT
                && !self.layout.scene.obstructed(attack.camera.into(), p.center.into(), VISION)
        });
        panes.dedup_by_key(|p| p.window);
        let primary = detected
            .iter()
            .copied()
            .reduce(|best, x| if x.0 >= best.0 { x } else { best })
            .map(|d| d.1);
        for (_, target, center, hitbox) in detected {
            // The stock call passes the victim's center of mass as the direction.
            let mut h = handler(center.into(), Some(target) == primary);
            h.hitbox = hitbox;
            if !self.deal_damage(srv, target, h.clone()) {
                swing.play_audio = Some(false);
                continue;
            }
            let allowed = self.hitmarker_allowed(&h, target);
            swing.play_audio = Some(allowed);
            if allowed {
                self.sized_hitmarker(srv, id, 1., true);
            }
            swing.damaged.push(target);
        }
        for pane in panes {
            // Glass is never the primary target.
            let h = handler(pane.center.into(), false);
            if !self.damage_window(srv, pane.window, h.damage, Some(&h.attacker)) {
                swing.play_audio = Some(false);
                continue;
            }
            swing.play_audio = Some(true);
            swing.windows += 1;
            self.sized_hitmarker(srv, id, 1., true);
        }
        if !swing.damaged.is_empty() || swing.windows > 0 {
            swing.result = HitResult::HitPlayer;
        } else if let Some((camera, rotation)) = self.camera_pose(srv, id) {
            let end: Vector<f32> = camera + rotation * Vector::z() * RADIUS;
            if self.layout.scene.obstructed(camera.into(), end.into(), ATTACK) {
                swing.result = HitResult::HitWall;
            }
        }
        swing
    }
}
