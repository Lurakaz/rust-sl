//! Snowpile: the Christmas piles that hand out snowballs.
use crate::{
    inventory::{AddReason, ItemType},
    World,
};
use sl_core::Server;

/// StandardDistanceVerification(8f) of Snowpile.VerificationRule.
const REACH: f32 = 8.;
/// The _remainingUses SyncVar.
const USES: u64 = 4;

pub(crate) struct Snowpile {
    /// The pile's own identity. The room identities around it list the same
    /// component again.
    net: Option<u32>,
    views: Vec<(u32, usize)>,
    colliders: Vec<(u8, [f32; 3])>,
    uses: i32,
    /// _initialUses.
    full: i32,
    /// _regenerationDuration when _regenerate is set.
    regeneration: Option<f32>,
    timer: f32,
}

impl World {
    pub(crate) fn register_snowpile(
        &mut self,
        net: u32,
        component: usize,
        colliders: Vec<(u8, [f32; 3])>,
        uses: i32,
        regeneration: Option<f32>,
    ) {
        let near = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001);
        let same = |p: &&mut Snowpile| p.colliders.iter().zip(&colliders).all(|(a, b)| a.0 == b.0 && near(&a.1, &b.1));
        let own = (component == 0).then_some(net);
        match self.snowpiles.iter_mut().find(same) {
            Some(pile) => {
                pile.net = pile.net.or(own);
                pile.views.push((net, component));
            }
            None => self.snowpiles.push(Snowpile {
                net: own,
                views: vec![(net, component)],
                colliders,
                uses,
                full: uses,
                regeneration,
                timer: 0.,
            }),
        }
    }

    fn set_snowpile_uses(&mut self, pile: usize, uses: i32) {
        self.snowpiles[pile].uses = uses;
        for i in 0..self.snowpiles[pile].views.len() {
            let (net, component) = self.snowpiles[pile].views[i];
            self.edit::<crate::state::Snowpile>(net, component, USES).uses = uses;
        }
    }

    /// Snowpile.ServerInteract.
    pub(crate) fn interact_snowpile(&mut self, srv: &mut Server, player: u32, net: u32, collider: u8) -> bool {
        let Some(i) = self.snowpiles.iter().position(|p| p.net == Some(net)) else {
            return false;
        };
        let point = self.snowpiles[i].colliders.iter().rev().find(|c| c.0 == collider).map(|c| c.1);
        if !point.is_some_and(|p| self.verify_interaction_within(srv, player, p, REACH))
            || self.snowpiles[i].uses <= 0
            || !self.current_role(player).is_some_and(|r| r.has_inventory())
            || self.inventory(player).is_some_and(|inv| inv.items.iter().any(|(_, i)| i.kind == ItemType::Snowball))
        {
            return true;
        }
        if self.server_add_item_reason(srv, player, ItemType::Snowball, AddReason::PickedUp, 0).is_some() {
            self.set_snowpile_uses(i, self.snowpiles[i].uses - 1);
        }
        true
    }

    /// Snowpile.ServerUpdate: the used piles of the surface grow back.
    pub(crate) fn update_snowpiles(&mut self, dt: f32) {
        for i in 0..self.snowpiles.len() {
            let pile = &mut self.snowpiles[i];
            let Some(duration) = pile.regeneration.filter(|_| pile.uses < pile.full) else {
                continue;
            };
            pile.timer += dt;
            if pile.timer >= duration {
                pile.timer = 0.;
                self.set_snowpile_uses(i, self.snowpiles[i].uses + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId as Role, test_support::Lobby};

    #[tokio::test]
    async fn piles_give_one_snowball_at_a_time_and_grow_back_outside() {
        let mut l = Lobby::christmas(1, 1).await;
        let a = l.players[0];
        l.set_role(a, Role::ClassD);
        assert!(l.world.snowpiles.iter().all(|p| p.net.is_some() && p.uses == 3));
        let (net, point) = {
            let pile = l.world.snowpiles.iter().find(|p| p.regeneration == Some(40.)).unwrap();
            (pile.net.unwrap(), pile.colliders[0].1)
        };
        let uses = |l: &Lobby| l.world.get::<crate::state::Snowpile>(net, 0).unwrap().uses;
        l.server.identity_mut(a).unwrap().position = point;
        l.server.identity_mut(a).unwrap().position[0] += 11.3;
        assert!(l.world.interact_snowpile(&mut l.server, a, net, 0));
        assert_eq!(uses(&l), 3);
        // 8 m of reach, 1.4 times that for the lag.
        l.server.identity_mut(a).unwrap().position[0] -= 0.2;
        l.world.interact_snowpile(&mut l.server, a, net, 0);
        l.world.interact_snowpile(&mut l.server, a, net, 0);
        assert_eq!(uses(&l), 2);
        let items: Vec<_> = l.world.inventory(a).unwrap().items.iter().map(|(_, i)| i.kind).collect();
        assert_eq!(items, [ItemType::Snowball]);
        l.world.update_snowpiles(39.);
        assert_eq!(uses(&l), 2);
        l.world.update_snowpiles(1.1);
        l.world.update_snowpiles(100.);
        assert_eq!(uses(&l), 3);
        assert!(!l.world.interact_snowpile(&mut l.server, a, a, 0));
        // SCPs without an inventory get nothing.
        l.set_role(a, Role::Scp173);
        l.server.identity_mut(a).unwrap().position = point;
        l.world.interact_snowpile(&mut l.server, a, net, 0);
        assert_eq!(uses(&l), 3);
    }

    #[tokio::test]
    async fn no_piles_outside_of_christmas() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        assert!(l.world.snowpiles.is_empty());
    }
}
