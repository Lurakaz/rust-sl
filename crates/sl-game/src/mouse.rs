//! SqueakSpawner: the mouse that sometimes hides in the evacuation shelter.
use crate::World;
use rapier3d::prelude::{ColliderHandle, Isometry, SharedShape};
use sl_core::Server;
use sl_mirror::rpc::function_hash;

const GLASS_LAYER: usize = 14;
const HIT_MOUSE: &str = "System.Void SqueakSpawner::TargetHitMouse(Mirror.NetworkConnection)";

/// The spawn chance in percent and the box of each mouse: center, rotation and half
/// size, relative to the room.
pub(crate) type Mice = (i32, Vec<Bounds>);
type Bounds = ([f32; 3], [f32; 4], [f32; 3]);

pub(crate) struct Mouse {
    pub net: u32,
    component: usize,
    pub collider: ColliderHandle,
}

impl World {
    /// SqueakSpawner.Awake.
    pub(crate) fn register_mice(&mut self, net: u32, component: usize, room: &Isometry<f32>, (chance, mice): &Mice) {
        let picked = {
            let mut random = crate::unity_random::stream();
            (random.index(100) as i32 <= *chance).then(|| random.index(mice.len()))
        };
        if let Some(i) = picked {
            self.spawn_mouse(net, component, room, mice, i);
        }
    }

    fn spawn_mouse(&mut self, net: u32, component: usize, room: &Isometry<f32>, mice: &[Bounds], i: usize) {
        let collider = self.insert_mouse(room, mice, i);
        self.edit::<crate::state::SqueakSpawner>(net, component, 1).mouse = i as u8 + 1;
        self.mouse = Some(Mouse { net, component, collider });
    }

    fn insert_mouse(&mut self, room: &Isometry<f32>, mice: &[Bounds], i: usize) -> ColliderHandle {
        let (center, rotation, half) = mice[i];
        let pose = room * crate::layout::geometry::pose(center, rotation);
        let shape = SharedShape::cuboid(half[0], half[1], half[2]);
        self.layout.scene.insert_shapes([(pose, shape, GLASS_LAYER)], false)[0]
    }

    /// SqueakInteraction.Damage: only the attacker hears about it.
    pub(crate) fn hit_mouse(&self, srv: &mut Server, attacker: Option<u32>) -> bool {
        let Some((mouse, session)) = self.mouse.as_ref().zip(attacker.and_then(|id| self.sessions.get(&id))) else {
            return false;
        };
        let hash = function_hash(HIT_MOUSE);
        srv.send_target_rpc(Some(session.conn), mouse.net, mouse.component as u8, hash, &[], sl_core::RELIABLE);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{damage::{DamageHandler, Kind}, test_support::Lobby};

    #[tokio::test]
    async fn a_mouse_can_be_shot() {
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.world.mouse = None;
        assert!(!l.world.hit_mouse(&mut l.server, Some(a)));
        // The shelter holds one spawner with nine mice.
        let mice = crate::layout::mice();
        assert_eq!((mice.0, mice.1.len()), (10, 9));
        let room = Isometry::translation(0., 500., 0.);
        let collider = l.world.insert_mouse(&room, &mice.1, 3);
        l.world.mouse = Some(Mouse { net: a, component: 0, collider });
        assert_eq!(l.world.target_of(collider), Some(a));
        let handler = DamageHandler::new(Kind::Scp1507, 5., l.world.footprint(a));
        assert!(l.world.damage_target(&mut l.server, a, &handler, Default::default()));
        // Nobody is told without an attacker.
        let nobody = DamageHandler::new(Kind::Warhead, 5., Default::default());
        assert!(!l.world.damage_target(&mut l.server, a, &nobody, Default::default()));
    }
}
