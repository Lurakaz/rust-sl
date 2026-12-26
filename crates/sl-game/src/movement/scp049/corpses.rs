//! RagdollAbilityBase and the two seven-second corpse interactions.
use super::{PlayerRoleManager, Recipients, Role, World};
use crate::{roles::RoleChangeReason, stats::StatId};
use rapier3d::prelude::Vector;
use sl_core::Server;
use sl_mirror::{NetworkReader, NetworkWriter};
use sl_plugin::api::{Player, Ragdoll};

const RESURRECT: &str = "Scp049ResurrectAbility";
const CONSUME: &str = "ZombieConsumeAbility";
const INDICATORS: &str = "Scp049ResurrectIndicators";
/// Scp049ResurrectAbility.RangeSqr.
const RESURRECT_RANGE_SQR: f32 = 3.5;

#[derive(Default, Clone, Copy)]
pub(in crate::movement) struct CorpseAction {
    ragdoll: Option<u32>,
    completion: f64,
    /// _ragdollTransform: the linked transform the ability started on.
    part: usize,
}

impl CorpseAction {
    pub(in crate::movement) fn active(&self) -> bool {
        self.completion != 0.
    }
    pub(in crate::movement) fn write(&self, world: &World, w: &mut NetworkWriter, error: u8) {
        if let Some(net) = self
            .ragdoll
            .filter(|n| world.deaths.ragdolls.contains_key(n))
        {
            w.write_u32(net);
            w.write_u8(0);
        } else {
            w.write_u32(0);
        }
        w.write_f64(self.completion);
        w.write_u8(error);
    }
}

impl World {
    /// RagdollAbilityBase.IsCorpseNearby.
    pub(in crate::movement) fn corpse_near(&self, srv: &Server, id: u32, net: u32, range_squared: f32) -> bool {
        self.corpse_part(srv, id, net, range_squared).is_some()
    }
    fn corpse_part(&self, srv: &Server, id: u32, net: u32, range_squared: f32) -> Option<usize> {
        self.deaths.rigs.near(net, srv.identity(id)?.position.into(), range_squared)
    }
    /// RagdollAbilityBase.ServerValidateAny.
    fn corpse_kept(&self, srv: &Server, id: u32, net: u32, part: usize) -> bool {
        let actor = srv.identity(id).map(|i| Vector::from(i.position));
        actor.zip(self.deaths.rigs.part(net, part)).is_some_and(|(a, b)| (a - b).norm_squared() < RESURRECT_RANGE_SQR)
    }

    fn can_revive(&self, net: u32) -> bool {
        let Some(body) = self.deaths.ragdolls.get(&net) else {
            return false;
        };
        !self.skin_claimed(net) && !matches!(
            body.handler.kind,
            crate::damage::Kind::Scp3114 {
                kind: crate::damage::Scp3114Attack::SkinSteal(_),
                ..
            }
        ) && self.sessions.contains_key(&body.hub)
            && self
                .current_role(body.hub)
                .is_some_and(|r| r.role == Role::Spectator)
            && self
                .movement
                .resurrections
                .get(&body.hub)
                .copied()
                .unwrap_or(0)
                < 2
    }

    fn can_begin_revive(&self, now: f64, id: u32, net: u32) -> bool {
        if !self.can_revive(net) {
            return false;
        }
        let body = &self.deaths.ragdolls[&net];
        if body.role == Role::Scp0492 {
            return body.handler.kind.has_attacker()
                && self.movement.dead_zombies.contains(&body.hub);
        }
        let age_limit = if self.movement.doctors[&id].dead_targets.contains(&body.hub) {
            18.
        } else {
            12.
        };
        now - body.creation <= age_limit
            && (body.role.is_human() || crate::movement::visibility::flamingo(body.role))
    }

    fn consume_error(&self, id: u32, net: u32) -> u8 {
        let body = &self.deaths.ragdolls[&net];
        if body.consumed {
            2
        } else if !body.role.is_human() {
            3
        } else if (1. - self.stats(id).unwrap().normalized(StatId::Health)).abs() < 1e-6 {
            8
        } else if self.movement.motors.iter().any(|(&other, m)| {
            m.corpse.active()
                && m.corpse.ragdoll == Some(net)
                && self
                    .current_role(other)
                    .is_some_and(|r| r.role == Role::Scp0492)
        }) {
            9
        } else {
            0
        }
    }

    fn send_corpse(&self, srv: &mut Server, id: u32, error: u8) {
        let class = if self.movement.doctors.contains_key(&id) {
            RESURRECT
        } else {
            CONSUME
        };
        let action = self.movement.motors[&id].corpse;
        self.server_send_rpc(srv, id, class, Recipients::Ready, |w| {
            action.write(self, w, error)
        });
    }

    pub(crate) fn corpse_input(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Ok(reference) = r.read_network_behaviour() else {
            return;
        };
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        let doctor = self.movement.doctors.contains_key(&id);
        let Some(body) = reference
            .filter(|b| b.component_index == 0 && self.deaths.ragdolls.contains_key(&b.net_id))
        else {
            if m.corpse.active() {
                if doctor {
                    self.movement.motors.get_mut(&id).unwrap().corpse.completion = 0.;
                }
                self.send_corpse(srv, id, u8::from(!doctor));
            }
            return;
        };
        let net = body.net_id;
        let part = self.corpse_part(srv, id, net, if doctor { RESURRECT_RANGE_SQR } else { 3.3 });
        let Some(part) = part.filter(|_| !m.corpse.active()) else {
            return;
        };
        let error = if doctor {
            // LabAPI's default CanResurrect maps all failed begins to TargetInvalid.
            if self.can_begin_revive(srv.local_time(), id, net) {
                0
            } else {
                5
            }
        } else {
            self.consume_error(id, net)
        };
        let (player, ragdoll) = (Player(id), Ragdoll(net));
        let allowed = error != 0
            || if doctor {
                let target = Some(self.deaths.ragdolls[&net].hub).filter(|h| self.sessions.contains_key(h));
                allowed!(self, srv, Scp049StartingResurrection { player, ragdoll, target: target.map(Player) })
            } else {
                allowed!(self, srv, Scp0492ConsumingCorpse { player, ragdoll })
            };
        // ResurrectError.TargetInvalid and ConsumeError.TargetNotValid.
        let error = if allowed { error } else if doctor { 5 } else { 3 };
        if error == 0 {
            let m = self.movement.motors.get_mut(&id).unwrap();
            m.corpse = CorpseAction {
                ragdoll: Some(net),
                completion: srv.local_time() + 7.,
                part,
            };
            if !doctor {
                m.speeds[2..4].fill(crate::layout::settings(Role::Scp0492).unwrap().speeds[3]);
                m.bloodlust.simulated_until = m.corpse.completion;
            }
        }
        self.send_corpse(srv, id, error);
    }

    pub(in crate::movement) fn tick_corpse(&mut self, srv: &mut Server, id: u32) {
        let Some(m) = self.movement.motors.get(&id) else {
            return;
        };
        if !m.corpse.active() {
            return;
        }
        let Some(net) = m.corpse.ragdoll else { return };
        let doctor = self.movement.doctors.contains_key(&id);
        let valid = !doctor || (self.can_revive(net) && self.corpse_kept(srv, id, net, m.corpse.part));
        if valid {
            if srv.local_time() < m.corpse.completion {
                return;
            }
            let (player, ragdoll) = (Player(id), Ragdoll(net));
            let hub = self.deaths.ragdolls.get(&net).map_or(0, |body| body.hub);
            if doctor && !allowed!(self, srv, Scp049Resurrecting { player, ragdoll, target: Player(hub) }) {
                // The corpse stays.
            } else if doctor {
                let body = &self.deaths.ragdolls[&net];
                let owner = body.hub;
                let next = if crate::movement::visibility::flamingo(body.role) {
                    Role::ZombieFlamingo
                } else {
                    Role::Scp0492
                };
                if self.movement.doctors[&id].dead_targets.contains(&owner) {
                    let shield = self.stats(id).unwrap().cur(StatId::HumeShield);
                    let max = self.hume_provider(srv, id).0;
                    self.set_hume(srv, id, (shield + 200.).min(max));
                }
                // SpectatorRole.DisableRole restores DeathPosition. Recover to the
                // doctor's position if the restored pose has no ground under it.
                let point = self
                    .deaths
                    .positions
                    .get(&owner)
                    .copied()
                    .unwrap_or(self.deaths.ragdolls[&net].point);
                self.server_set_role(
                    srv,
                    owner,
                    PlayerRoleManager {
                        role: next,
                        reason: RoleChangeReason::Revived,
                        point,
                        ..Default::default()
                    },
                );
                let at = srv.identity(owner).unwrap().position;
                let mut down = at;
                down[1] -= 1.;
                if !self
                    .layout
                    .scene
                    .obstructed(at, down, crate::layout::geometry::DEFAULT_LAYER)
                {
                    self.override_position(srv, owner, srv.identity(id).unwrap().position);
                }
                srv.destroy(net, self);
                tell!(self, srv, Scp049Resurrected { player, target: Player(owner) });
            } else {
                let already_consumed = self
                    .deaths
                    .ragdolls
                    .get_mut(&net)
                    .is_some_and(|r| std::mem::replace(&mut r.consumed, true));
                if !already_consumed {
                    self.stats_mut(id).heal(100.);
                    tell!(self, srv, Scp0492ConsumedCorpse { player, ragdoll });
                }
            }
        }
        self.movement.motors.get_mut(&id).unwrap().corpse.completion = 0.;
        self.send_corpse(srv, id, 0);
    }

    pub(crate) fn send_resurrect_lists(&mut self, srv: &mut Server, viewer: u32) {
        let Some(conn) = self.sessions.get(&viewer).map(|s| s.conn) else {
            return;
        };
        for doc in self.movement.doctors.values_mut() {
            doc.last_indicator = None;
        }
        for (&id, doc) in &self.movement.doctors {
            self.server_send_rpc(srv, id, INDICATORS, Recipients::Conn(conn), |w| {
                w.write_u8(0);
                for &net in &doc.indicators {
                    w.write_u32(net);
                }
            });
        }
    }

    /// The server adds at most one new indicator per update. If none is
    /// available, it revalidates and removes one existing entry.
    pub(super) fn update_indicators(&mut self, srv: &mut Server, id: u32) {
        let now = srv.local_time();
        let Some(doc) = self.movement.doctors.get(&id) else {
            return;
        };
        let add = self
            .deaths
            .ragdolls
            .iter()
            .filter_map(|(&net, r)| {
                (now - r.creation > f64::from(0.16f32)
                    && !doc.indicators.contains(&net)
                    && self.can_begin_revive(now, id, net))
                .then_some(net)
            })
            .min();
        let (mode, net) = if let Some(net) = add {
            self.movement
                .doctors
                .get_mut(&id)
                .unwrap()
                .indicators
                .push(net);
            (1, net)
        } else if let Some(i) = doc
            .indicators
            .iter()
            .position(|&net| !self.can_begin_revive(now, id, net))
        {
            (
                2,
                self.movement
                    .doctors
                    .get_mut(&id)
                    .unwrap()
                    .indicators
                    .remove(i),
            )
        } else {
            return;
        };
        self.movement.doctors.get_mut(&id).unwrap().last_indicator = Some((mode, net));
        for (&viewer, session) in &self.sessions {
            if viewer == id
                || self
                    .current_role(viewer)
                    .is_some_and(|r| matches!(r.role, Role::Spectator | Role::Overwatch))
            {
                self.server_send_rpc(srv, id, INDICATORS, Recipients::Conn(session.conn), |w| {
                    w.write_u8(mode);
                    w.write_u32(net);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        damage::{DamageHandler, Kind, KILL},
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    fn cmd(l: &mut Lobby, id: u32, net: u32) {
        let role = l.world.current_role(id).unwrap().role;
        let mut payload = net.to_le_bytes().to_vec();
        if net != 0 {
            payload.push(0);
        }
        l.world.process_subroutine(
            &mut l.server,
            id,
            Received {
                index: if role == Role::Scp049 { 3 } else { 4 },
                role: role as i8,
                target: 0,
                payload,
            },
        );
    }
    fn kill(l: &mut Lobby, id: u32, attacker: u32) -> u32 {
        let h = DamageHandler::new(Kind::Scp049(0), KILL, l.world.footprint(attacker));
        assert!(l.world.deal_damage(&mut l.server, id, h));
        let net = *l.world.deaths.ragdolls.keys().max().unwrap();
        l.drain();
        net
    }

    #[tokio::test]
    async fn revive_cancel_complete_and_block_second_revive() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (doc, human) = (l.players[0], l.players[1]);
        l.set_role(doc, Role::Scp049);
        l.set_role(human, Role::ClassD);
        let net = kill(&mut l, human, doc);
        let actor = l.server.identity(doc).unwrap().position;
        l.server.identity_mut(net).unwrap().position = actor;
        l.world.deaths.ragdolls.get_mut(&net).unwrap().creation = -0.2;
        l.world.update_indicators(&mut l.server, doc);
        let mut add = vec![1];
        add.extend(net.to_le_bytes());
        assert_eq!(&l.outgoing(human, MESSAGE)[0][6..], add);
        l.drain();
        cmd(&mut l, doc, net);
        let mut payload = net.to_le_bytes().to_vec();
        payload.push(0);
        payload.extend(7f64.to_le_bytes());
        payload.push(0);
        assert_eq!(&l.outgoing(doc, MESSAGE)[0][6..], payload);
        assert!(l.world.movement.motors[&doc].ability_locked());
        cmd(&mut l, doc, 0);
        assert!(!l.world.movement.motors[&doc].ability_locked());
        cmd(&mut l, doc, net);
        l.world
            .movement
            .motors
            .get_mut(&doc)
            .unwrap()
            .corpse
            .completion = -1.;
        l.world.tick_corpse(&mut l.server, doc);
        assert_eq!(l.world.current_role(human).unwrap().role, Role::Scp0492);
        assert_eq!(
            l.world.current_role(human).unwrap().reason,
            RoleChangeReason::Revived
        );
        assert!(l.server.identity(net).is_none());
        assert!(!l.world.deaths.ragdolls.contains_key(&net));
        let second = kill(&mut l, human, doc);
        assert!(l.world.can_begin_revive(99., doc, second));
        l.world.refuse_revive(human);
        assert!(!l.world.can_begin_revive(99., doc, second));
    }

    #[tokio::test]
    async fn consume_rejects_contention_cancellation_and_reuse() {
        let mut l = Lobby::new(3, Default::default()).await;
        let (one, two, human) = (l.players[0], l.players[1], l.players[2]);
        l.set_role(one, Role::Scp0492);
        l.set_role(two, Role::Scp0492);
        l.set_role(human, Role::ClassD);
        let net = kill(&mut l, human, one);
        let position = l.server.identity(one).unwrap().position;
        l.server.identity_mut(net).unwrap().position = position;
        cmd(&mut l, one, net);
        assert_eq!(l.outgoing(one, MESSAGE)[0].last(), Some(&8));
        for id in [one, two] {
            l.world.stats_mut(id).set(StatId::Health, 200., 0.);
        }
        cmd(&mut l, one, net);
        cmd(&mut l, two, net);
        cmd(&mut l, one, 0);
        let messages = l.outgoing(one, MESSAGE);
        assert_eq!(
            messages
                .iter()
                .map(|v| *v.last().unwrap())
                .collect::<Vec<_>>(),
            [0, 9, 1]
        );
        assert!(l.world.movement.motors[&one].corpse.active());
        l.world
            .movement
            .motors
            .get_mut(&one)
            .unwrap()
            .corpse
            .completion = -1.;
        l.world.tick_corpse(&mut l.server, one);
        assert_eq!(l.world.stats(one).unwrap().cur(StatId::Health), 300.);
        assert!(l.world.deaths.ragdolls[&net].consumed);
        cmd(&mut l, two, net);
        assert_eq!(l.outgoing(one, MESSAGE).last().unwrap().last(), Some(&2));
    }
}
