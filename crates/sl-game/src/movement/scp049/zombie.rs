//! ZombieAttackAbility sends a trigger and a separately backtracked hit.
use super::{is_enemy, DamageHandler, Kind, Recipients, Role, World};
use sl_core::Server;
use sl_mirror::NetworkReader;

const ATTACK: &str = "ZombieAttackAbility";

impl World {
    pub(crate) fn zombie_attack(&mut self, srv: &mut Server, id: u32, r: &mut NetworkReader<'_>) {
        let Some(m) = self.movement.motors.get_mut(&id) else {
            return;
        };
        let Ok(wp) = r.read_u8() else { return };
        if wp == 0 {
            m.bloodlust.attack_result = None;
            self.animation_cue(crate::movement::bodies::Cue::Trigger(id, "Attack"));
            self.server_send_rpc(srv, id, ATTACK, Recipients::Ready, |_| {});
            return;
        }
        let now = srv.local_time();
        if !m.bloodlust.attack.tolerant_is_ready(now) {
            return;
        }
        let Some(attack) = self.read_melee(srv, id, r, wp, true) else {
            return;
        };
        let mut best = None;
        for other in self.hub_ids() {
            if !self
                .current_role(other)
                .is_some_and(|r| is_enemy(Role::Scp0492.team(), r.role.team()))
            {
                continue;
            }
            let Some(score) = attack.score(self, srv, other, 0.5, 0.7) else {
                continue;
            };
            if best.is_none_or(|(prev, _)| score >= prev) {
                best = Some((score, other));
            }
        }
        let mut result = attack.strike_windows(self, srv, id, 0.5, 0.7, 40.);
        if let Some((_, target)) = best {
            let h = DamageHandler::new(Kind::Scp049(2), 40., self.footprint(id));
            result |= if !self.deal_damage(srv, target, h) {
                8
            } else if self.is_dead(target) {
                6
            } else {
                2
            };
        }
        let b = &mut self.movement.motors.get_mut(&id).unwrap().bloodlust;
        b.attack_result = Some(result);
        b.attack.trigger(now, f64::from(1.3f32));
        self.server_send_rpc(srv, id, ATTACK, Recipients::Ready, |w| w.write_u8(result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        stats::StatId,
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    #[tokio::test]
    async fn trigger_and_low_precision_hit_choose_one_target_and_reject_repeat() {
        let mut l = Lobby::new(3, Default::default()).await;
        let (z, a, b) = (l.players[0], l.players[1], l.players[2]);
        l.set_role(z, Role::Scp0492);
        l.set_role(a, Role::Scientist);
        l.set_role(b, Role::Scientist);
        l.server.identity_mut(a).unwrap().position[2] += 0.8;
        l.server.identity_mut(b).unwrap().position[2] += 1.;
        l.drain();
        let cmd = |l: &mut Lobby, payload: Vec<u8>| {
            l.world.process_subroutine(
                &mut l.server,
                z,
                Received {
                    index: 3,
                    role: 10,
                    target: 0,
                    payload,
                },
            )
        };
        cmd(&mut l, vec![0]);
        let payload = vec![32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 127];
        cmd(&mut l, payload.clone());
        cmd(&mut l, payload);
        let messages = l.outgoing(z, MESSAGE);
        assert_eq!(messages.len(), 2);
        assert_eq!(&messages[0][5..], &[0]);
        assert_eq!(&messages[1][5..], &[1, 2]);
        assert_eq!(l.world.stats(a).unwrap().cur(StatId::Health), 60.);
        assert_eq!(l.world.stats(b).unwrap().cur(StatId::Health), 100.);
    }
}
