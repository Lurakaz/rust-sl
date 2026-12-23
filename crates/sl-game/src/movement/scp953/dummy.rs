//! The commands of an SCP-953 dummy.
use super::*;
use crate::{
    dummies::keys::{Edge, Key, Listener},
    voice_lines::assets,
};

/// Scp953QuickDisguiseAbility.KeyHoldThreshold.
const QUICK_HOLD: f32 = 0.4;

/// PopulateDummyActions names of Scp953DisguiseRegistry, in FORMS order.
pub(crate) const FORM_NAMES: [&str; 16] = [
    "Chaos Marauder Disguise",
    "Chaos Repressor Disguise",
    "Chaos Rifleman Disguise",
    "Class-D Disguise",
    "Facility Guard Disguise",
    "NTF Captain Disguise",
    "NTF Private Disguise",
    "NTF Sergeant Disguise",
    "Scientist Disguise",
    "SCP-049 Disguise",
    "SCP-096 Disguise",
    "SCP-106 Disguise",
    "SCP-173 Disguise",
    "SCP-939 Disguise",
    "SCP-953 Reveal Form",
    "Zombie Disguise",
];

impl World {
    /// Scp953PolymorphicAbility.ClientRequestDisguise.
    pub(crate) fn request_dummy_form(&mut self, srv: &mut Server, id: u32, form: usize) {
        self.dummy_send(srv, id, POLYMORPHIC, |_, w| {
            w.write_i32(form as i32);
            w.write_u8(0);
        });
    }

    pub(in crate::movement) fn update_dummy_fox(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener, dt: f32) {
        let Some(f) = self.movement.foxes.get(&id) else {
            return;
        };
        let now = srv.local_time();
        let grounded = self.movement.motors.get(&id).is_some_and(|m| m.grounded);
        match class {
            SLASH => {
                let zombie = f.zombie_attack();
                let allowed = (f.fully_revealed() || zombie) && f.hunt.fully(false);
                let attack = if zombie { &crate::movement::dummy::ZOMBIE } else { &crate::movement::dummy::SLASH };
                self.dummy_attack(srv, id, class, a, dt, attack, allowed);
            }
            HUNT => self.dummy_press(srv, id, class, a, Key::Sneak, dt),
            BEWITCH => {
                if a.update(Key::ToggleFlashlight, true, dt) != Edge::None {
                    let held = a.held;
                    self.dummy_send(srv, id, class, |_, w| w.write_bool(held));
                }
            }
            POUNCE => {
                let pressable = f.pounce_idle() && f.hunt.fully(true);
                let ready = f.state == PounceState::Charging && f.pounce_held >= CHARGE_TIME - TOLERANCE;
                let (requested, recovering) = (f.pounce_requested, !f.recovery.is_ready(now));
                let edge = a.update(Key::Zoom, pressable, dt);
                let held = a.held;
                if edge != Edge::None {
                    self.dummy_send(srv, id, class, |_, w| {
                        w.write_bool(held);
                        w.write_bool(requested);
                    });
                }
                // UpdateKeyPressTime.
                if held && recovering {
                    a.force_release();
                }
                let shoot = a.keys.held(Key::Shoot);
                if ready && grounded && !requested && shoot {
                    self.dummy_send(srv, id, class, |_, w| {
                        w.write_bool(held);
                        w.write_bool(true);
                    });
                }
            }
            GRAPPLE => {
                let deciding = f.state == PounceState::LandGrapple && f.decision == 0;
                let expired = f.elapsed >= DECIDE_TIME + self.movement.den.extra_time;
                if self.pouncing(id) {
                    if let Some((target, there)) = self.dummy_leap_target(srv, id, dt) {
                        let at = srv.identity(id).map_or([0.; 3], |i| i.position);
                        let kind = if self.can_grapple(target) { request::HIT_GRAPPLE } else { request::HIT_REGULAR };
                        self.dummy_send(srv, id, class, |world, w| {
                            w.write_u8(kind);
                            world.write_relative_position(w, at);
                            crate::movement::write_hub(world, w, Some(target));
                            world.write_relative_position(w, there.into());
                        });
                    }
                    return;
                }
                a.update(Key::Shoot, true, dt);
                if !deciding {
                    return;
                }
                let (kill, disguise) = (a.keys.down(Key::Shoot), a.keys.down(Key::Zoom));
                let decision = if expired || grounded && kill {
                    DECISION_KILL
                } else if grounded && disguise {
                    DECISION_DISGUISE
                } else {
                    return;
                };
                self.dummy_send(srv, id, class, |_, w| {
                    w.write_u8(request::DECISION);
                    w.write_u8(decision);
                });
            }
            // It only opens the menu of the owner.
            POLYMORPHIC => {
                a.update(Key::Scp953DisguiseMenu, true, dt);
            }
            "Scp953QuickDisguiseAbility" => {
                let next = if f.target_disguised() { Some(REVEAL) } else { f.previous };
                a.update(Key::Reload, true, dt);
                if a.time >= QUICK_HOLD {
                    a.force_release();
                    if let Some(form) = next {
                        self.request_dummy_form(srv, id, form);
                    }
                }
            }
            "VoiceLineManagerSubroutine" => self.update_test_lines(srv, id, a, dt),
            _ => {}
        }
    }

    /// TestVoiceLineTrigger.Update; `started` is the end of the line being played.
    fn update_test_lines(&mut self, srv: &mut Server, id: u32, a: &mut Listener, dt: f32) {
        let now = srv.local_time();
        let Some(index) = a.line else {
            return;
        };
        if a.started.is_some_and(|end| now < end) {
            return;
        }
        if a.delay > 0. {
            a.delay -= dt;
            return;
        }
        let lines = &assets().scp953;
        let Some(&line) = lines.test.get(index) else {
            a.line = None;
            return;
        };
        let take = self.fox_line(srv, id, "TestVoiceLineTrigger", line);
        let length = lines.lines[usize::from(line)].1.get(usize::from(take)).copied().unwrap_or(0.);
        a.started = Some(now + f64::from(length));
        a.delay = lines.test_delay;
        a.line = Some(index + 1);
    }
}
