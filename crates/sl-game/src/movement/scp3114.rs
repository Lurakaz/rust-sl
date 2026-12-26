//! SCP-3114. Ragdoll references are Mirror NetworkBehaviours, player references
//! are recyclable player IDs. Both are distinct from the enclosing subroutine ID.
use crate::HashMap;
use super::{MovementEffect, PlayerId, PlayerRoleManager, Role, World};
use crate::{
    damage::{DamageHandler, Kind, Scp3114Attack},
    roles::{is_enemy, SpawnPoint, MANAGER},
    stats::StatId,
    subroutines::{AbilityCooldown, Recipients, TolerantAbilityCooldown},
};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{NetworkReader, NetworkWriter, WireWrite};
use sl_plugin::api::{Player, Ragdoll};

const IDENTITY: &str = "Scp3114Identity";
const DISGUISE: &str = "Scp3114Disguise";
const STRANGLE: &str = "Scp3114Strangle";
const DANCE: &str = "Scp3114Dance";
const SLAP: &str = "Scp3114Slap";
const STRANGLE_AUDIO: &str = "Scp3114StrangleAudio";
const INDICATORS: &str = "Scp3114Indicators";
/// Scp3114StrangleAudio.MinSyncCooldownSeconds.
const CHOKE_SYNC_COOLDOWN: f64 = 0.2f32 as f64;
/// Scp3114Indicators `_showDelay`.
const INDICATOR_DELAY: f64 = 0.16f32 as f64;

/// Scp3114Indicators: `_availableRagdolls` and the last list RPC (null for FullResync).
#[derive(Default)]
pub(super) struct Indicators {
    bodies: Vec<u32>,
    last: Option<(u8, u32)>,
}

/// Scp3114History.LoggedIdentity: nickname, role and time; None is "No disguise".
type LoggedIdentity = (Option<(String, Role)>, f64);
/// Scp3114History.RoundInstance.
struct RoundInstance {
    nickname: String,
    spawned: f64,
    history: Vec<LoggedIdentity>,
}
/// Scp3114History.RoundOverallHistory.
#[derive(Default)]
pub(super) struct History {
    /// `_prevRoundId`.
    round: Option<i32>,
    instances: Vec<RoundInstance>,
    /// `_historyIndex` by player.
    index: HashMap<u32, usize>,
}
impl History {
    /// Scp3114History.ResetObject keeps the instance with an empty history.
    pub(super) fn forget(&mut self, id: u32) {
        if let Some(i) = self.index.remove(&id) {
            if let Some(instance) = self.instances.get_mut(i) {
                instance.history.clear();
            }
        }
    }
    fn log(&mut self, id: u32, identity: Option<(String, Role)>, now: f64) {
        if let Some(i) = self.index.get(&id).and_then(|&i| self.instances.get_mut(i)) {
            i.history.push((identity, now));
        }
    }
}
/// Scp3114History.AppendTime.
fn elapsed(now: f64, then: f64) -> String {
    let s = (now - then).max(0.) as u64;
    format!("{}m {}s", s / 60, s % 60)
}
/// PlayerRolesUtils.GetColoredName for the HumanRole templates.
pub(crate) fn colored_name(role: Role) -> String {
    let color = match role {
        Role::ClassD => "FF8000",
        Role::Scientist => "FFFF7C",
        Role::NtfSpecialist => "00AFFF",
        Role::ChaosConscript => "559101",
        Role::NtfSergeant => "0096FF",
        Role::NtfCaptain => "003DCA",
        Role::NtfPrivate => "70C3FF",
        Role::Tutorial => "FF00B0",
        Role::FacilityGuard => "556278",
        Role::ChaosRifleman => "008F1C",
        Role::ChaosMarauder => "066328",
        Role::ChaosRepressor => "15853D",
        _ => return "<color=red>Unknown role</color>".into(),
    };
    format!("<color=#{color}FF>{}</color>", crate::join::role_name(role))
}

#[derive(Default, Clone, Copy)]
pub(super) struct Skeleton {
    body: u32,
    active: bool,
    unit: u8,
    equip_end: f64,
    cooldown: AbilityCooldown,
    duration: AbilityCooldown,
    slap: TolerantAbilityCooldown,
    window: AbilityCooldown,
    strangle: AbilityCooldown,
    grip: Option<Grip>,
    dance: Option<[f32; 3]>,
    variant: u8,
    lines: [u16; 7],
    busy_until: f64,
    idle: f32,
    /// Scp3114StrangleAudio._isChoking, _syncKillTime and _syncCooldown.
    choking: bool,
    kill_time: f64,
    choke_sync: AbilityCooldown,
}
#[derive(Clone, Copy)]
struct Grip {
    target: u32,
    positions: [SpawnPoint; 2],
    started: f64,
    blocked: f32,
}
impl Skeleton {
    fn status(&self) -> u8 {
        if self.equip_end != 0. {
            1
        } else if self.active {
            2
        } else {
            0
        }
    }
    fn write_body(&self, w: &mut NetworkWriter) {
        w.write_u32(self.body);
        if self.body != 0 {
            w.write_u8(0)
        }
    }
}

impl World {
    pub(crate) fn clear_grip(&mut self, id: u32) {
        if let Some(s) = self.movement.skeletons.remove(&id) {
            if let Some(g) = s.grip {
                self.set_movement_effect(g.target, MovementEffect::Strangled, 0);
                let (player, target) = (Player(id), Player(g.target));
                self.tell_later(|_| sl_plugin::events::Scp3114Released { player, target });
            }
        }
    }
    pub(crate) fn skeleton_change(&mut self, srv: &mut Server, id: u32, next: Role) {
        self.clear_grip(id);
        self.movement.skin_indicators.remove(&id);
        // Scp3114History.ResetObject.
        self.movement.skin_history.forget(id);
        // RagdollIndicatorsBase.OnRoleChanged.
        if matches!(next, Role::Spectator | Role::Overwatch) {
            if let Some(conn) = self.sessions.get(&id).map(|s| s.conn) {
                for owner in self.movement.skin_indicators.keys().copied().collect::<Vec<_>>() {
                    self.movement.skin_indicators.get_mut(&owner).unwrap().last = None;
                    self.sync_skin_indicators(srv, owner, Recipients::Conn(conn));
                }
            }
        }
        if let Some((&owner, _)) = self
            .movement
            .skeletons
            .iter()
            .find(|(_, s)| s.grip.is_some_and(|g| g.target == id))
        {
            self.end_grip(srv, owner, 1);
        }
        if next == Role::Scp3114 {
            self.spawn_starting_bodies(srv, id);
            self.movement.skin_indicators.insert(id, Default::default());
            // Scp3114History.SpawnObject.
            let now = srv.local_time();
            let nickname = self.footprint(id).nickname.unwrap_or_default();
            let round = Some(self.round.uptime_rounds);
            let history = &mut self.movement.skin_history;
            if history.round != round {
                *history = History { round, ..Default::default() };
            }
            history.index.insert(id, history.instances.len());
            history.instances.push(RoundInstance {
                nickname,
                spawned: now,
                history: vec![(None, now)],
            });
            self.movement.skeletons.insert(
                id,
                Skeleton {
                    idle: 30.,
                    busy_until: 6.,
                    ..Default::default()
                },
            );
        }
    }
    pub(crate) fn skin_claimed(&self, net: u32) -> bool {
        self.movement
            .skeletons
            .values()
            .any(|s| s.body == net && s.equip_end != 0.)
    }
    pub(crate) fn sync_skeleton(&self, srv: &mut Server, id: u32, to: Recipients) {
        let Some(s) = self.movement.skeletons.get(&id) else {
            return;
        };
        self.server_send_rpc(srv, id, IDENTITY, to, |w| {
            s.duration.write(w);
            s.write_body(w);
            w.write_u8(s.unit);
            w.write_u8(s.status());
        });
        if matches!(to, Recipients::Conn(_)) {
            if s.equip_end != 0. {
                self.send_equip(srv, id, to, 0)
            }
            if s.dance.is_some() {
                self.send_dance(srv, id, to)
            }
            if s.grip.is_some() {
                self.send_grip(srv, id, to, 0)
            }
            if !s.window.is_ready(srv.local_time()) {
                self.send_grip(srv, id, to, 5)
            }
        }
    }
    fn send_equip(&self, srv: &mut Server, id: u32, to: Recipients, error: u8) {
        let s = &self.movement.skeletons[&id];
        self.server_send_rpc(srv, id, DISGUISE, to, |w| {
            s.write_body(w);
            w.write_f64(s.equip_end);
            w.write_u8(error);
            s.cooldown.write(w);
        });
    }
    fn send_dance(&self, srv: &mut Server, id: u32, to: Recipients) {
        let s = &self.movement.skeletons[&id];
        self.server_send_rpc(srv, id, DANCE, to, |w| {
            w.write_bool(s.dance.is_some());
            w.write_u8(s.variant)
        });
    }
    fn send_grip(&self, srv: &mut Server, id: u32, to: Recipients, kind: u8) {
        let s = &self.movement.skeletons[&id];
        self.server_send_rpc(srv, id, STRANGLE, to, |w| {
            w.write_u8(kind);
            if kind == 5 {
                s.window.write(w);
                return;
            }
            s.strangle.write(w);
            if let Some(grip) = s.grip {
                PlayerId(self.player_id(grip.target).unwrap_or_default())
                    .write_to(w)
                    .unwrap();
                for pos in grip.positions {
                    pos.write_position(w)
                }
            }
        });
    }
    fn skeleton_line(&mut self, srv: &mut Server, id: u32, line: usize) {
        // Label order: kill slap, kill strangle, slap, idle, reveal, equip, strangle.
        const LINES: [(f64, f64, f32); 7] = [
            (0., 2., 1.),
            (0., 2., 1.),
            (1., 1., 0.5),
            (40., 6., 0.503),
            (1., 5., 1.),
            (0., 4., 0.75),
            (0., 4.5, 0.75),
        ];
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        let now = srv.local_time();
        let (idle, duration, chance) = LINES[line];
        if now < s.busy_until + idle || crate::unity_random::stream().value() > chance {
            return;
        }
        s.busy_until = now + duration;
        let index = s.lines[line].wrapping_add(1);
        s.lines[line] = index;
        self.server_send_rpc(srv, id, "Scp3114VoiceLines", Recipients::Ready, |w| {
            w.write_u8(line as u8);
            w.write_u16(index)
        });
    }
    fn cancel_skin(&mut self, srv: &mut Server, id: u32) {
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        s.equip_end = 0.;
        s.cooldown.trigger(srv.local_time(), 5.);
        if !self.deaths.ragdolls.contains_key(&s.body) {
            s.body = 0
        }
        self.server_drop_everything(srv, id);
        self.movement.skin_history.log(id, None, srv.local_time());
        self.log(crate::server_logs::Module::ClassChange, crate::server_logs::Type::GameEvent, "is no longer disguised.");
        self.send_equip(srv, id, Recipients::Ready, 0);
        self.sync_skeleton(srv, id, Recipients::Ready);
    }
    fn reveal(&mut self, srv: &mut Server, id: u32, forced: bool) {
        let player = Player(id);
        if self.movement.skeletons[&id].status() != 2 || !allowed!(self, srv, Scp3114Revealing { player, forced }) {
            return;
        }
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        s.duration.clear();
        s.active = false;
        s.window.trigger(srv.local_time(), 12.);
        if !self.deaths.ragdolls.contains_key(&s.body) {
            s.body = 0
        }
        self.server_drop_everything(srv, id);
        self.edit::<PlayerRoleManager>(id, MANAGER, 0).disguise = None;
        self.movement.skin_history.log(id, None, srv.local_time());
        self.log(crate::server_logs::Module::ClassChange, crate::server_logs::Type::GameEvent, "is no longer disguised.");
        self.sync_skeleton(srv, id, Recipients::Ready);
        self.send_grip(srv, id, Recipients::Ready, 5);
        self.skeleton_line(srv, id, 4);
        tell!(self, srv, Scp3114Revealed { player, forced });
    }
    fn equip_skin(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(reference) = r.read_network_behaviour() else {
            return;
        };
        let s = &self.movement.skeletons[&id];
        let Some(reference) = reference else {
            if s.equip_end != 0. {
                self.cancel_skin(srv, id)
            }
            return;
        };
        let net = reference.net_id;
        let Some(body) = self.deaths.ragdolls.get(&net) else {
            return;
        };
        if reference.component_index != 0
            || s.equip_end != 0.
            || !s.cooldown.is_ready(srv.local_time())
            || s.grip.is_some()
            || !self.corpse_near(srv, id, net, 3.5)
        {
            return;
        }
        let error = if !body.role.is_human() {
            6
        } else if matches!(
            body.handler.kind,
            Kind::Scp3114 {
                kind: Scp3114Attack::SkinSteal(_),
                ..
            }
        ) || self.skin_claimed(net)
        {
            4
        } else if s.status() == 2 {
            5
        } else if !allowed!(self, srv, Scp3114Disguising { player: Player(id), ragdoll: Ragdoll(net) }) {
            6
        } else {
            0
        };
        if error == 0 {
            let s = self.movement.skeletons.get_mut(&id).unwrap();
            s.body = net;
            s.unit = self.deaths.units.get(&net).copied().unwrap_or_default();
            s.equip_end = srv.local_time() + 5.;
            s.duration.clear();
            self.server_drop_everything(srv, id);
            self.skeleton_line(srv, id, 5);
            self.sync_skeleton(srv, id, Recipients::Ready);
        }
        self.send_equip(srv, id, Recipients::Ready, error);
    }
    fn finish_skin(&mut self, srv: &mut Server, id: u32, net: u32) {
        let body = &self.deaths.ragdolls[&net];
        let role = body.role;
        let identity = (body.nickname.clone().unwrap_or_default(), role);
        // Scp3114History.ServerLogIdentity builds a line with the owner but logs only this part.
        let text = format!("is now impersonating {}, playing as {}.", identity.0, crate::join::role_name(role));
        self.log(crate::server_logs::Module::ClassChange, crate::server_logs::Type::GameEvent, &text);
        self.movement.skin_history.log(id, Some(identity), srv.local_time());
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        s.equip_end = 0.;
        s.idle = 30.;
        s.active = true;
        s.duration.trigger(srv.local_time(), 150.);
        s.window.next_use = 0.;
        self.server_drop_everything(srv, id);
        self.edit::<PlayerRoleManager>(id, MANAGER, 0).disguise = Some(role);
        self.sync_skeleton(srv, id, Recipients::Ready);
        self.steal_skin(net);
        self.server_send_rpc(
            srv,
            id,
            "Scp3114RagdollToBonesConverter",
            Recipients::Ready,
            |w| {
                w.write_u32(net);
                w.write_u8(0)
            },
        );
        self.send_equip(srv, id, Recipients::Ready, 0);
        tell!(self, srv, Scp3114Disguised { player: Player(id), ragdoll: Ragdoll(net) });
    }
    pub(crate) fn skeleton_input(
        &mut self,
        srv: &mut Server,
        id: u32,
        class: &str,
        r: &mut NetworkReader<'_>,
    ) {
        let Some(s) = self.movement.skeletons.get(&id) else {
            return;
        };
        match class {
            DISGUISE => self.equip_skin(srv, id, r),
            "Scp3114Reveal" => self.reveal(srv, id, false),
            SLAP if s.status() == 0 && s.grip.is_none() => self.skeleton_slap(srv, id, r),
            STRANGLE => self.strangle(srv, id, r),
            DANCE => {
                let Ok(on) = r.read_bool() else { return };
                if on && s.status() != 0 {
                    return;
                }
                let s = self.movement.skeletons.get_mut(&id).unwrap();
                if on {
                    s.variant = crate::unity_random::stream().int(0, 255) as u8;
                    s.dance = srv.identity(id).map(|i| i.position);
                } else {
                    s.dance = None
                }
                let dance = s.variant;
                self.send_dance(srv, id, Recipients::Ready);
                if on {
                    tell!(self, srv, Scp3114Danced { player: Player(id), dance });
                }
            }
            _ => {}
        }
    }
    fn skeleton_hit(
        &mut self,
        srv: &mut Server,
        id: u32,
        target: u32,
        kind: Scp3114Attack,
        damage: f32,
    ) -> bool {
        let h = DamageHandler::new(
            Kind::Scp3114 {
                kind,
                starting_ragdoll: false,
            },
            damage,
            self.footprint(id),
        );
        self.deal_damage(srv, target, h)
    }
    fn skeleton_slap(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(wp) = r.read_u8() else { return };
        if wp == 0 {
            self.animation_cue(super::bodies::Cue::Trigger(id, "SlapTrigger"));
            self.server_send_rpc(srv, id, SLAP, Recipients::Ready, |_| {});
            return;
        }
        let now = srv.local_time();
        if !self.movement.skeletons[&id].slap.tolerant_is_ready(now) {
            return;
        }
        let Some(attack) = self.read_melee(srv, id, r, wp, true) else {
            return;
        };
        self.movement
            .skeletons
            .get_mut(&id)
            .unwrap()
            .slap
            .trigger(now, 0.5);
        let target = self
            .sessions
            .keys()
            .copied()
            .filter(|&n| {
                self.current_role(n)
                    .is_some_and(|role| is_enemy(Role::Scp3114.team(), role.role.team()))
            })
            .filter_map(|n| Some((attack.score(self, srv, n, 0.8, 1.)?, n)))
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut result = attack.strike_windows(self, srv, id, 0.8, 1., 20.);
        if let Some((_, target)) = target {
            result |= if !self.skeleton_hit(srv, id, target, Scp3114Attack::Slap, 20.) {
                8
            } else if self.is_dead(target) {
                self.skeleton_line(srv, id, 0);
                let shield = self.stats(id).unwrap().cur(StatId::HumeShield);
                self.set_hume(srv, id, (shield + 175.).min(self.hume_provider(srv, id).0));
                6
            } else {
                self.skeleton_line(srv, id, 2);
                2
            };
        }
        self.server_send_rpc(srv, id, SLAP, Recipients::Ready, |w| w.write_u8(result));
    }
    /// Strangling, dancing, DanceVariant and the DisguiseStatus.
    pub(super) fn skeleton_pose(&self, id: u32) -> Option<(bool, bool, u8, u8)> {
        let s = self.movement.skeletons.get(&id)?;
        Some((s.grip.is_some(), s.dance.is_some(), s.variant, s.status()))
    }
    /// Not AbilityBlocked: no disguise and nobody being strangled.
    pub(super) fn skeleton_free(&self, id: u32) -> bool {
        self.movement.skeletons.get(&id).is_some_and(|s| s.status() == 0 && s.grip.is_none())
    }
    /// Scp3114Strangle.SyncTarget.
    pub(super) fn gripped(&self, id: u32) -> Option<u32> {
        Some(self.movement.skeletons.get(&id)?.grip?.target)
    }
    /// The timers Scp3114Strangle.Update checks before ClientAttack.
    pub(super) fn can_strangle(&self, id: u32, now: f64) -> bool {
        self.skeleton_free(id) && self.movement.skeletons.get(&id).is_some_and(|s| {
            !s.window.is_ready(now) && s.strangle.is_ready(now) && s.slap.base.is_ready(now)
        })
    }
    pub(super) fn blocked_grip(&self, srv: &Server, id: u32, target: u32) -> bool {
        let (Some(a), Some(b)) = (self.camera(srv, id), self.camera(srv, target)) else {
            return true;
        };
        self.layout
            .scene
            .obstructed(a.into(), b.into(), crate::layout::geometry::ATTACK)
    }
    fn acquire(&self, srv: &Server, id: u32, r: &mut NetworkReader<'_>) -> Option<Grip> {
        let target = self.read_hub(r).ok()??;
        if !is_enemy(Role::Scp3114.team(), self.current_role(target)?.role.team())
            || self.spawn_protected(target)
            || self.blocked_grip(srv, id, target)
        {
            return None;
        }
        let victim = Vector::from(self.backtracked_position(
            srv,
            target,
            self.read_position(r)?,
            0.4,
            0.,
            true,
        )?);
        let actor = Vector::from(self.backtracked_position(
            srv,
            id,
            self.read_position(r)?,
            0.1,
            0.15,
            true,
        )?);
        let delta = victim - actor;
        if delta.norm_squared() > 1.8 * 1.8 {
            return None;
        }
        let destination = actor + delta.try_normalize(1e-6).unwrap_or_default();
        let positions = [
            self.layout.relative(destination.into(), 0.)?,
            self.layout.relative(actor.into(), 0.)?,
        ];
        Some(Grip {
            target,
            positions,
            started: srv.local_time(),
            blocked: 0.,
        })
    }
    fn strangle(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let now = srv.local_time();
        let s = &self.movement.skeletons[&id];
        if s.grip.is_some() {
            self.end_grip(srv, id, 3);
            return;
        }
        if !s.strangle.is_ready(now)
            || !s.slap.base.is_ready(now)
            || s.window.is_ready(now)
            || s.status() != 0
            || r.remaining() == 0
        {
            return;
        }
        let player = Player(id);
        let grip = self
            .acquire(srv, id, r)
            .filter(|g| allowed!(self, srv, Scp3114Strangling { player, target: Player(g.target) }));
        let Some(grip) = grip else {
            self.end_grip(srv, id, 3);
            return;
        };
        self.movement.skeletons.get_mut(&id).unwrap().grip = Some(grip);
        self.set_movement_locked(id, true);
        self.set_movement_effect(grip.target, MovementEffect::Strangled, 1);
        self.skeleton_line(srv, id, 6);
        self.send_grip(srv, id, Recipients::Ready, 0);
        tell!(self, srv, Scp3114Strangled { player, target: Player(grip.target) });
    }
    fn end_grip(&mut self, srv: &mut Server, id: u32, kind: u8) {
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        let grip = s.grip.take();
        if kind != 4 {
            s.strangle.trigger(
                srv.local_time(),
                match kind {
                    1 => 5.,
                    2 => 3.,
                    _ => 1.,
                },
            )
        }
        if let Some(g) = grip {
            self.set_movement_locked(id, false);
            self.set_movement_effect(g.target, MovementEffect::Strangled, 0);
        }
        self.send_grip(srv, id, Recipients::Ready, kind);
        if let Some(g) = grip {
            tell!(self, srv, Scp3114Released { player: Player(id), target: Player(g.target) });
        }
    }
    pub(crate) fn interrupt_grip(&mut self, srv: &mut Server, id: u32) {
        if self
            .movement
            .skeletons
            .get(&id)
            .and_then(|s| s.grip)
            .is_some_and(|g| srv.local_time() - g.started >= 0.6)
        {
            self.end_grip(srv, id, 2);
        }
    }
    pub(super) fn sync_skin_indicators(&self, srv: &mut Server, id: u32, to: Recipients) {
        let Some(list) = self.movement.skin_indicators.get(&id) else {
            return;
        };
        let class = if self.movement.flamingos.contains_key(&id) {
            super::scp1507::INDICATORS
        } else {
            INDICATORS
        };
        self.server_send_rpc(srv, id, class, to, |w| match list.last {
            Some((kind, net)) => {
                w.write_u8(kind);
                w.write_u32(net);
            }
            None => {
                w.write_u8(0);
                list.bodies.iter().for_each(|&net| w.write_u32(net));
            }
        });
    }
    /// Scp1507Indicators.ValidateRagdoll, or Scp3114Indicators.ValidateRagdoll:
    /// human bodies whose skin is left, while SCP-3114 isn't disguised.
    fn skin_available(&self, id: u32, net: u32, now: f64) -> bool {
        if self.movement.flamingos.contains_key(&id) {
            return self.can_revive_flamingo(id, net, now);
        }
        self.movement.skeletons.get(&id).is_some_and(|s| s.status() != 2)
            && self.deaths.ragdolls.get(&net).is_some_and(|r| {
                r.role.is_human()
                    && !matches!(
                        r.handler.kind,
                        Kind::Scp3114 {
                            kind: Scp3114Attack::SkinSteal(_),
                            ..
                        }
                    )
            })
    }
    /// RagdollIndicatorsBase.Update: one addition or removal per frame.
    pub(super) fn update_body_indicators(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let Some(list) = self.movement.skin_indicators.get(&id) else {
            return;
        };
        let add = self
            .deaths
            .ragdolls
            .iter()
            .filter(|(net, r)| now - r.creation > INDICATOR_DELAY && !list.bodies.contains(net))
            .map(|(&net, _)| net)
            .filter(|&net| self.skin_available(id, net, now))
            .min();
        let old = list.bodies.iter().position(|&net| !self.skin_available(id, net, now));
        let list = self.movement.skin_indicators.get_mut(&id).unwrap();
        list.last = Some(match (add, old) {
            (Some(net), _) => {
                list.bodies.push(net);
                (1, net)
            }
            (None, Some(i)) => (2, list.bodies.remove(i)),
            _ => return,
        });
        for (&viewer, session) in &self.sessions {
            if viewer == id
                || self
                    .current_role(viewer)
                    .is_some_and(|r| matches!(r.role, Role::Spectator | Role::Overwatch))
            {
                self.sync_skin_indicators(srv, id, Recipients::Conn(session.conn));
            }
        }
    }

    /// Strangled.EstimatedTimeToKill.
    fn estimated_kill_time(&self, target: u32, elapsed: f64) -> f32 {
        let hp = self
            .stats(target)
            .map_or(0., |s| s.cur(StatId::Health) + s.cur(StatId::Ahp));
        let rate = (5. + 5. * elapsed) as f32;
        (-rate + (rate * rate + 10. * hp).sqrt()) / 5.
    }
    /// Scp3114StrangleAudio.UpdateServer.
    fn tick_strangle_audio(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let Some(&s) = self.movement.skeletons.get(&id) else {
            return;
        };
        let time = match s.grip {
            None if !s.choking => return,
            None => 0.,
            Some(_) if !s.choke_sync.is_ready(now) => return,
            Some(g) => now + f64::from(self.estimated_kill_time(g.target, now - g.started)),
        };
        let s = self.movement.skeletons.get_mut(&id).unwrap();
        s.choking = s.grip.is_some();
        if s.choking {
            s.kill_time = time;
            s.choke_sync.trigger(now, CHOKE_SYNC_COOLDOWN);
        }
        self.server_send_rpc(srv, id, STRANGLE_AUDIO, Recipients::Ready, |w| {
            w.write_u8(0);
            w.write_f64(time)
        });
    }
    /// Scp3114StrangleAudio's Scp3114Strangle.ServerOnKill listener.
    fn strangle_kill_audio(&mut self, srv: &mut Server, id: u32) {
        let position = srv.identity(id).map_or([0.; 3], |i| i.position);
        self.server_send_rpc(srv, id, STRANGLE_AUDIO, Recipients::Ready, |w| {
            w.write_u8(1);
            self.write_relative_position(w, position)
        });
    }

    /// Scp3114HistoryCommand.
    pub(crate) fn skin_history(&self, now: f64, arg: Option<&str>) -> String {
        let empty = History::default();
        let history = if self.movement.skin_history.round == Some(self.round.uptime_rounds) {
            &self.movement.skin_history
        } else {
            &empty
        };
        let list = &history.instances;
        if list.is_empty() {
            return "There are no recorded SCP-3114 instances this round.".into();
        }
        let index = match arg {
            Some(a) => a.parse().unwrap_or(-1),
            None if list.len() == 1 => 0,
            None => {
                let mut out = String::from("Multiple instances of SCP-3114 have been recorded during this round, please run this command again with a specified ID argument.\nList of instances, indexed by their ID:");
                for (i, r) in list.iter().enumerate() {
                    out += &format!("\n[{i}] -> {}, spawned {} ago.", r.nickname, elapsed(now, r.spawned));
                }
                return out;
            }
        };
        let Some(r) = usize::try_from(index).ok().and_then(|i| list.get(i)) else {
            return "Argument out of range: Invalid instance ID.".into();
        };
        let mut out = format!(
            "\nIdentity history of {}, spawned as SCP-3114 [ID: {index}], {} ago:",
            r.nickname,
            elapsed(now, r.spawned)
        );
        for (identity, time) in &r.history {
            out += &format!("\n({} ago) ", elapsed(now, *time));
            match identity {
                Some((name, role)) if !name.is_empty() => out += &format!("{name} ({})", colored_name(*role)),
                _ => out += "<color=red>No disguise</color>",
            }
        }
        out
    }

    pub(super) fn tick_skeleton(&mut self, srv: &mut Server, id: u32, dt: f32) {
        self.tick_skin(srv, id, dt);
        self.update_body_indicators(srv, id);
        self.tick_strangle_audio(srv, id);
    }
    fn tick_skin(&mut self, srv: &mut Server, id: u32, dt: f32) {
        let Some(&s) = self.movement.skeletons.get(&id) else {
            return;
        };
        let now = srv.local_time();
        if s.status() == 2 {
            if s.duration.is_ready(now) || !self.deaths.ragdolls.contains_key(&s.body) {
                self.reveal(srv, id, true)
            }
        } else {
            let idle = &mut self.movement.skeletons.get_mut(&id).unwrap().idle;
            *idle -= dt;
            if *idle <= 0. {
                *idle = 30.;
                self.skeleton_line(srv, id, 3)
            }
            if s.equip_end != 0. {
                if !self.deaths.ragdolls.contains_key(&s.body)
                    || !self.corpse_near(srv, id, s.body, 3.5)
                {
                    self.cancel_skin(srv, id)
                } else if now >= s.equip_end {
                    self.finish_skin(srv, id, s.body)
                }
            }
        }
        let Some(actor) = srv.identity(id).map(|i| i.position) else {
            return;
        };
        if s.dance
            .is_some_and(|p| crate::tesla::distance(actor, p).powi(2) >= 2.5)
        {
            self.movement.skeletons.get_mut(&id).unwrap().dance = None;
            self.send_dance(srv, id, Recipients::Ready);
        }
        let Some(mut g) = s.grip else { return };
        let Some(target) = srv.identity(g.target) else {
            self.end_grip(srv, id, 1);
            return;
        };
        let [x, y, z] = std::array::from_fn(|i| target.position[i] - actor[i]);
        g.blocked = if self.blocked_grip(srv, id, g.target) {
            g.blocked + dt
        } else {
            0.
        };
        if y.abs() > 4. || x * x + z * z > 6. || g.blocked > 0.5 {
            self.end_grip(srv, id, 4);
            return;
        }
        self.movement.skeletons.get_mut(&id).unwrap().grip = Some(g);
        self.server_select_item(srv, g.target, 0);
        let damage = (5. + 5. * (now - g.started) as f32) * dt;
        if self.skeleton_hit(srv, id, g.target, Scp3114Attack::Strangulation, damage)
            && self.is_dead(g.target)
        {
            self.skeleton_line(srv, id, 1);
            self.strangle_kill_audio(srv, id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };
    fn cmd(l: &mut Lobby, index: u8, payload: Vec<u8>) {
        l.world.process_subroutine(
            &mut l.server,
            l.players[0],
            Received {
                index,
                target: 0,
                role: 23,
                payload,
            },
        );
    }
    #[tokio::test]
    async fn starting_bodies_skin_and_reveal() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else {
            unreachable!()
        };
        l.set_role(a, Role::Scp3114);
        l.set_role(b, Role::Scientist);
        assert_eq!(l.world.deaths.ragdolls.len(), 2);
        let (&net, body) = l
            .world
            .deaths
            .ragdolls
            .iter()
            .find(|(_, d)| d.role == Role::ClassD)
            .unwrap();
        assert_eq!(body.hub, 0);
        assert_eq!(l.world.stats(a).unwrap().cur(StatId::Health), 2300.);
        let pos = l.server.identity(net).unwrap().position;
        l.server.identity_mut(a).unwrap().position = pos;
        l.drain();
        let mut payload = net.to_le_bytes().to_vec();
        payload.push(0);
        cmd(&mut l, 3, payload.clone());
        assert_eq!(l.world.movement.skeletons[&a].status(), 1);
        assert!(l.world.skin_claimed(net));
        l.world.movement.skeletons.get_mut(&a).unwrap().equip_end = -1.;
        l.world.tick_skeleton(&mut l.server, a, 0.1);
        assert_eq!(
            l.world.current_role(a).unwrap().disguise,
            Some(Role::ClassD)
        );
        let frames = l.outgoing(a, MESSAGE);
        assert!(frames
            .iter()
            .any(|p| p[2] == 1 && p[5] == 23 && p.last() == Some(&2)));
        assert!(frames.iter().any(|p| p[2] == 12 && p[6..] == payload));
        cmd(&mut l, 9, vec![]);
        assert!(l.world.current_role(a).unwrap().disguise.is_none());
        assert!(
            l.world.movement.skeletons[&a]
                .window
                .remaining(l.server.local_time())
                > 11.
        );
        cmd(&mut l, 3, payload);
        assert!(!l.world.skin_claimed(net));
        l.set_role(a, Role::Scp3114);
        assert_eq!(l.world.deaths.ragdolls.len(), 2);
    }
    #[tokio::test]
    async fn slap_dance_and_grip() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else {
            unreachable!()
        };
        l.set_role(a, Role::Scp3114);
        l.set_role(b, Role::Scientist);
        l.server.identity_mut(b).unwrap().position[2] += 1.;
        l.drain();
        cmd(&mut l, 13, vec![1]);
        assert_eq!(l.outgoing(a, MESSAGE)[0][6], 1);
        cmd(&mut l, 13, vec![0]);
        cmd(&mut l, 6, vec![0]);
        cmd(&mut l, 6, vec![32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 127]);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), 80.);
        let mut w = NetworkWriter::new();
        PlayerId(l.world.player_id(b).unwrap())
            .write_to(&mut w)
            .unwrap();
        for id in [b, a] {
            l.world
                .live_role(&l.server, id)
                .point
                .write_position(&mut w)
        }
        let s = l.world.movement.skeletons.get_mut(&a).unwrap();
        s.slap.base = Default::default();
        s.window.trigger(l.server.local_time(), 12.);
        cmd(&mut l, 7, w.as_slice().to_vec());
        assert!(l.world.movement.skeletons[&a].grip.is_some());
        l.world.tick_skeleton(&mut l.server, a, 0.2);
        assert!(l.world.stats(b).unwrap().cur(StatId::Health) < 80.);
        cmd(&mut l, 7, vec![]);
        assert!(l.world.movement.skeletons[&a].grip.is_none());
    }
    #[tokio::test]
    async fn strangle_audio_tracks_the_estimated_kill() {
        let mut l = Lobby::new(2, Default::default()).await;
        let [a, b] = l.players[..] else { unreachable!() };
        l.set_role(a, Role::Scp3114);
        l.set_role(b, Role::Scientist);
        // 5 t + 2.5 t^2 = 100 health.
        let time = l.world.estimated_kill_time(b, 0.);
        assert!((5. * time + 2.5 * time * time - 100.).abs() < 1e-3);
        l.world.movement.skeletons.get_mut(&a).unwrap().grip = Some(Grip {
            target: b,
            positions: Default::default(),
            started: l.server.local_time(),
            blocked: 0.,
        });
        l.drain();
        l.world.tick_strangle_audio(&mut l.server, a);
        l.world.tick_strangle_audio(&mut l.server, a);
        let frames = l.outgoing(b, MESSAGE);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0][6], 0);
        assert!((f64::from_le_bytes(frames[0][7..15].try_into().unwrap()) - f64::from(time)).abs() < 1.);
        l.world.movement.skeletons.get_mut(&a).unwrap().grip = None;
        l.world.tick_strangle_audio(&mut l.server, a);
        l.world.tick_strangle_audio(&mut l.server, a);
        let frames = l.outgoing(b, MESSAGE);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0][7..15], [0; 8]);
    }
    #[tokio::test]
    async fn indicators_and_history_follow_disguises() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        assert!(l.world.skin_history(0., None).starts_with("There are no recorded"));
        l.set_role(a, Role::Scp3114);
        for body in l.world.deaths.ragdolls.values_mut() {
            body.creation = -1.;
            body.nickname = Some("Body".into());
        }
        l.drain();
        l.world.update_body_indicators(&mut l.server, a);
        l.world.update_body_indicators(&mut l.server, a);
        l.world.update_body_indicators(&mut l.server, a);
        let frames = l.outgoing(a, MESSAGE);
        assert_eq!(frames.len(), 2);
        assert!(frames.iter().all(|f| f[6] == 1));
        let net = *l.world.deaths.ragdolls.iter().find(|(_, d)| d.role == Role::ClassD).unwrap().0;
        l.world.movement.skeletons.get_mut(&a).unwrap().body = net;
        l.world.finish_skin(&mut l.server, a, net);
        l.outgoing(a, MESSAGE);
        l.world.update_body_indicators(&mut l.server, a);
        assert_eq!(l.outgoing(a, MESSAGE)[0][6], 2);
        let text = l.world.skin_history(65., None);
        assert!(text.contains("[ID: 0], 1m 5s ago:"), "{text}");
        assert!(text.contains("<color=red>No disguise</color>"));
        assert!(text.contains("Body (<color=#FF8000FF>Class-D Personnel</color>)"), "{text}");
        l.set_role(a, Role::Scp3114);
        assert!(l.world.skin_history(65., None).contains("[1] -> "));
        assert!(l.world.skin_history(65., Some("2")).starts_with("Argument out of range"));
        assert!(!l.world.skin_history(65., Some("0")).contains("No disguise"));
    }
}
