//! Christmas.Scp2536: the Christmas tree that visits players with gifts.
use crate::{
    layout::geometry::{pose, Pose},
    roles::{RoleTypeId as Role, Team},
    world::{Behaviour, Component},
    World,
};
use rapier3d::prelude::{ColliderHandle, Point, SharedShape, Vector};
use sl_core::{Identity, Server, RELIABLE};
use sl_mirror::{rpc::function_hash, NetworkWriter};
use std::collections::HashMap;

const ASSET: u32 = 1205960739;
const MOVE_TREE: &str =
    "System.Void Christmas.Scp2536.Scp2536Controller::RpcMoveTree(UnityEngine.Vector3,UnityEngine.Quaternion,System.Byte)";
const HIDE_TREE: &str = "System.Void Christmas.Scp2536.Scp2536Controller::RpcHideTree()";
const PLAY_DISAPPEAR: &str = "System.Void Christmas.Scp2536.Scp2536Controller::RpcPlayDisappear()";
const PLAY_TEAM_SPAWN: &str =
    "System.Void Christmas.Scp2536.Scp2536Controller::RpcPlayTeamSpawn(PlayerRoles.Team,UnityEngine.Vector3)";
const SET_GIFT_STATE: &str =
    "System.Void Christmas.Scp2536.Scp2536GiftController::RpcSetGiftState(System.Int32,System.Boolean)";
/// Component indices of Scp2536Controller and Scp2536GiftController.
const CONTROLLER: u8 = 0;
const GIFTS: u8 = 1;

/// Scp2536Controller: TimeBetweenAppearances, TimeBetweenRetries, AppearDelay,
/// AppearanceLifetime and DisappearDelay.
const BETWEEN_APPEARANCES: f32 = 60.;
const BETWEEN_RETRIES: f32 = 10.;
const APPEAR_DELAY: f32 = 3.;
const LIFETIME: f32 = 20.;
const DISAPPEAR_DELAY: f32 = 1.3;
const SCP_FREQUENCY: u32 = 5;
const WHITELISTED: [Team; 4] = [Team::ClassD, Team::Scientists, Team::FoundationForces, Team::ChaosInsurgency];
/// _minDistanceSqr and _maxDistanceSqr.
const MIN_DISTANCE: f32 = 2.;
const MAX_DISTANCE: f32 = 300.;
/// Scp2536GiftController.InteractionCooldown.
const COOLDOWN: f64 = 0.7;

/// Prefab root scale, trunk capsule (radius, height, center height) and the
/// gift boxes: position, y and w of the rotation, scale, center and size.
const SCALE: f32 = 0.15;
const TRUNK: [f32; 3] = [0.5, 18.7562, 9.467];
type GiftBox = ([f32; 3], [f32; 2], [f32; 3], [f32; 3], [f32; 3]);
const BOXES: [GiftBox; 5] = [
    ([-3.15, 0., -4.4], [-0.6136, 0.7896], [2.16; 3], [0.008, 0.4547, 0.0053], [0.8921, 0.911, 0.889]),
    ([1.75, 0., -5.42], [-0.5712, -0.8208], [3.25, 4., 4.], [0.0066, 0.2459, 0.0371], [0.9207, 0.4868, 1.345]),
    ([5.49, 0., -1.56], [-0.8215, -0.5702], [3., 4., 4.], [0.0001, 0.301, 0.0316], [1.1082, 0.6158, 0.5288]),
    ([-1.84, 0., -7.43], [0.8242, 0.5663], [3.; 3], [0.0017, 0.2469, -0.0001], [0.702, 0.5062, 0.6794]),
    // A SphereCollider of radius 0.4279.
    ([5.99, 0., -4.85], [-0.6214, 0.7835], [3.; 3], [0., 0.3178, 0.], [0.8559; 3]),
];
const ROUND_BOX: usize = 4;

struct Controller;
impl Behaviour for Controller {}

/// Where TeleportingLogicCoroutine waits.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Lobby,
    /// Before the next look for a target.
    Rest,
    Retry,
    Appearing([f32; 3], [f32; 4]),
    Present,
    Leaving,
}

pub(crate) struct Tree {
    net: u32,
    step: Step,
    wait: f32,
    /// _manifestationTracker.
    manifestations: u32,
    /// _ignoredPlayers.
    ignored: Vec<u32>,
    at: Pose,
    /// GiftBox.CanBeOpen.
    wrapped: [bool; 5],
    cooldowns: HashMap<u32, f64>,
    solids: Vec<ColliderHandle>,
}

fn trunk() -> SharedShape {
    let [radius, height, center] = TRUNK.map(|v| v * SCALE);
    let half = height / 2. - radius;
    SharedShape::capsule(Point::new(0., center - half, 0.), Point::new(0., center + half, 0.), radius)
}
fn gift(index: usize) -> (Pose, SharedShape) {
    let (at, [y, w], scale, center, size) = BOXES[index];
    let center = std::array::from_fn(|i| center[i] * scale[i] * SCALE);
    let half: [f32; 3] = std::array::from_fn(|i| size[i] * scale[i] * SCALE / 2.);
    let shape = if index == ROUND_BOX {
        SharedShape::ball(half[0])
    } else {
        SharedShape::cuboid(half[0], half[1], half[2])
    };
    (pose(at.map(|v| v * SCALE), [0., y, 0., w]) * pose(center, [0., 0., 0., 1.]), shape)
}

impl World {
    pub(super) fn spawn_tree(&mut self, srv: &mut Server) {
        let Some((meta, _)) = crate::death::prefab_meta(ASSET) else {
            return;
        };
        self.layout.pending = Some(vec![Component::new(Controller), Component::new(Controller)]);
        let mut identity = Identity::new(ASSET, 0, meta).named("SCP-2536 Tree(Clone)");
        identity.scale = [SCALE; 3];
        let net = srv.spawn(identity, None, self);
        self.holidays.tree = Some(Tree {
            net,
            step: Step::Lobby,
            wait: 0.,
            manifestations: 1,
            ignored: Vec::new(),
            at: Pose::identity(),
            wrapped: [false; 5],
            cooldowns: HashMap::new(),
            solids: Vec::new(),
        });
        self.place_tree(srv, [0.; 3], [0., 0., 0., 1.]);
    }
    pub(crate) fn has_tree(&self) -> bool {
        self.holidays.tree.is_some()
    }

    fn place_tree(&mut self, srv: &mut Server, position: [f32; 3], rotation: [f32; 4]) {
        let Some(tree) = self.holidays.tree.as_mut() else {
            return;
        };
        let scene = &mut self.layout.scene;
        scene.remove(&std::mem::take(&mut tree.solids));
        tree.at = pose(position, rotation);
        let at = tree.at;
        tree.solids = scene.insert_shapes([(at, trunk(), 0)], false);
        let gifts = (0..BOXES.len()).map(gift).map(|(local, shape)| (at * local, shape, 0));
        tree.solids.extend(scene.insert_shapes(gifts, true));
        if let Some(identity) = srv.identity_mut(tree.net) {
            (identity.position, identity.rotation) = (position, rotation);
        }
    }

    /// RpcMoveTree, which the host's client applies to the shared transform.
    pub(crate) fn move_tree(&mut self, srv: &mut Server, position: [f32; 3], rotation: [f32; 4], seed: u8) {
        let mut w = NetworkWriter::new();
        position.iter().chain(&rotation).for_each(|&v| w.write_f32(v));
        w.write_u8(seed);
        self.tree_rpc(srv, CONTROLLER, MOVE_TREE, &w);
        self.place_tree(srv, position, rotation);
    }
    fn tree_rpc(&self, srv: &mut Server, component: u8, name: &str, w: &NetworkWriter) {
        if let Some(tree) = &self.holidays.tree {
            srv.send_rpc(tree.net, component, function_hash(name), w.as_slice(), RELIABLE, true);
        }
    }
    fn set_gift_state(&mut self, srv: &mut Server, index: usize, wrapped: bool) {
        let mut w = NetworkWriter::new();
        w.write_i32(index as i32);
        w.write_bool(wrapped);
        self.tree_rpc(srv, GIFTS, SET_GIFT_STATE, &w);
        if let Some(tree) = self.holidays.tree.as_mut() {
            tree.wrapped[index] = wrapped;
        }
    }
    /// Scp2536GiftController.ServerPrepareGifts.
    pub(crate) fn prepare_gifts(&mut self, srv: &mut Server) {
        for i in 0..BOXES.len() {
            self.set_gift_state(srv, i, true);
        }
        self.inventory.gifts.reset();
    }

    /// Scp2536Controller.TeleportingLogicCoroutine.
    pub(crate) fn update_tree(&mut self, srv: &mut Server, dt: f32) {
        let started = self.round_started();
        let Some(tree) = self.holidays.tree.as_mut() else {
            return;
        };
        if tree.step == Step::Lobby {
            if started {
                (tree.step, tree.wait) = (Step::Rest, BETWEEN_APPEARANCES);
            }
            return;
        }
        tree.wait -= dt;
        if tree.wait > 0. {
            return;
        }
        let next = match tree.step {
            Step::Lobby | Step::Rest => (Step::Retry, BETWEEN_RETRIES),
            Step::Retry => match self.tree_target(srv) {
                Some((target, position, rotation)) => {
                    let team = self.current_role(target).map_or(Team::Dead, |r| r.role.team());
                    let tree = self.holidays.tree.as_mut().unwrap();
                    tree.ignored.push(target);
                    tree.manifestations += 1;
                    let mut w = NetworkWriter::new();
                    w.write_u8(team as u8);
                    position.iter().for_each(|&v| w.write_f32(v));
                    self.tree_rpc(srv, CONTROLLER, PLAY_TEAM_SPAWN, &w);
                    (Step::Appearing(position, rotation), APPEAR_DELAY)
                }
                None => (Step::Retry, BETWEEN_RETRIES),
            },
            Step::Appearing(position, rotation) => {
                self.prepare_gifts(srv);
                let seed = crate::unity_random::stream().int(0, 256) as u8;
                self.move_tree(srv, position, rotation, seed);
                (Step::Present, LIFETIME)
            }
            Step::Present => {
                self.tree_rpc(srv, CONTROLLER, PLAY_DISAPPEAR, &NetworkWriter::new());
                (Step::Leaving, DISAPPEAR_DELAY)
            }
            Step::Leaving => {
                // Only clients hide it: the server's transform stays behind.
                self.tree_rpc(srv, CONTROLLER, HIDE_TREE, &NetworkWriter::new());
                (Step::Rest, BETWEEN_APPEARANCES)
            }
        };
        let tree = self.holidays.tree.as_mut().unwrap();
        (tree.step, tree.wait) = next;
    }

    /// Scp2536Controller.PrevalidateTarget with the hub's role.
    fn tree_role(&self, id: u32) -> Option<Role> {
        self.current_role(id).map(|r| r.role).filter(|&r| !crate::movement::visibility::flamingo(r))
    }

    /// Scp2536Controller.ServerFindTarget.
    fn tree_target(&mut self, srv: &Server) -> Option<(u32, [f32; 3], [f32; 4])> {
        let tree = self.holidays.tree.as_ref()?;
        let scps = tree.manifestations > 0 && tree.manifestations.is_multiple_of(SCP_FREQUENCY);
        let mut teams = Vec::new();
        let hubs = self.hub_ids();
        for team in hubs.iter().filter_map(|&id| self.tree_role(id)).map(Role::team) {
            if !teams.contains(&team) && (WHITELISTED.contains(&team) || scps && team == Team::Scps) {
                teams.push(team);
            }
        }
        if teams.is_empty() {
            return None;
        }
        let team = if scps { Team::Scps } else { teams[crate::unity_random::stream().index(teams.len())] };
        let fits = |id: &u32| {
            self.tree_role(*id).is_some_and(|r| r.team() == team && r != Role::Scp0492)
                && !tree.ignored.contains(id)
                && self.movement.active(*id)
        };
        let targets: Vec<u32> = hubs.into_iter().filter(fits).collect();
        if targets.is_empty() {
            self.holidays.tree.as_mut()?.ignored.clear();
            return None;
        }
        let target = targets[crate::unity_random::stream().index(targets.len())];
        let (position, rotation) = self.tree_position(srv.identity(target)?.position)?;
        Some((target, position, rotation))
    }

    /// Scp2536Controller.CanFindPosition. The bounds it compares with the
    /// clutter connectors are those of a disabled collider: empty and at the
    /// world origin, where no connector stands.
    fn tree_position(&self, player: [f32; 3]) -> Option<([f32; 3], [f32; 4])> {
        let mut nearest = MAX_DISTANCE;
        let mut found = None;
        for (position, rotation) in self.layout.tree_spawnpoints() {
            let distance = (Vector::from(player) - Vector::from(position)).norm_squared();
            if distance >= MIN_DISTANCE && distance < nearest {
                (nearest, found) = (distance, Some((position, rotation)));
            }
        }
        found
    }

    /// Scp2536GiftController.ServerInteract.
    pub(crate) fn interact_tree(&mut self, srv: &mut Server, player: u32, net: u32, collider: u8) -> bool {
        const MAX_SLOTS: usize = 8;
        let Some(tree) = self.holidays.tree.as_ref().filter(|t| t.net == net) else {
            return false;
        };
        let index = usize::from(collider);
        let Some(&(local, ..)) = BOXES.get(index) else {
            return true;
        };
        let point = (tree.at * Point::from(local.map(|v| v * SCALE))).coords;
        if !self.verify_facility_interaction(srv, player, point.into()) {
            return true;
        }
        let Some(role) = self.tree_role(player) else {
            return true;
        };
        let scp = role.team() == Team::Scps && role != Role::Scp0492;
        if !role.is_human() && !scp || scp && self.inventory.gifts.anomalous_obtained(player) {
            return true;
        }
        if !self.holidays.tree.as_ref().is_some_and(|t| t.wrapped[index]) {
            return true;
        }
        if self.inventory(player).is_some_and(|i| i.items.len() >= MAX_SLOTS) {
            self.show_hint(srv, player, crate::hints::Hint::ItemsFull(MAX_SLOTS as u8));
            return true;
        }
        let now = srv.local_time();
        let cooldowns = &mut self.holidays.tree.as_mut().unwrap().cooldowns;
        if cooldowns.get(&player).is_some_and(|&last| now - last < COOLDOWN) {
            return true;
        }
        cooldowns.insert(player, now);
        self.set_gift_state(srv, index, false);
        // An exception of the gift only reaches the server's log.
        let _ = self.grant_random_gift(srv, player);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory::ItemType, test_support::Lobby};

    /// A started Christmas round with Class-D near a spawnpoint of the tree.
    async fn christmas(count: usize) -> (Lobby, [f32; 3]) {
        let mut l = Lobby::christmas(count, 1).await;
        let spot = l.world.layout.tree_spawnpoints()[0].0;
        for id in l.players.clone() {
            l.set_role(id, Role::ClassD);
            l.server.identity_mut(id).unwrap().position = [spot[0] + 1.6, spot[1], spot[2]];
        }
        l.world.force_round_start(&l.server);
        (l, spot)
    }
    #[tokio::test]
    async fn the_tree_visits_waits_and_leaves() {
        let (mut l, _) = christmas(1).await;
        let a = l.players[0];
        let step = |l: &Lobby| l.world.holidays.tree.as_ref().unwrap().step;
        let net = l.world.holidays.tree.as_ref().unwrap().net;
        l.world.update_tree(&mut l.server, 1.);
        l.world.update_tree(&mut l.server, 59.);
        assert_eq!(step(&l), Step::Rest);
        l.world.update_tree(&mut l.server, 1.);
        assert_eq!(step(&l), Step::Retry);
        l.world.update_tree(&mut l.server, 10.);
        let Step::Appearing(position, _) = step(&l) else { panic!("{:?}", step(&l)) };
        let player = Vector::from(l.server.identity(a).unwrap().position);
        let distance = (player - Vector::from(position)).norm_squared();
        assert!((MIN_DISTANCE..MAX_DISTANCE).contains(&distance));
        assert_ne!(l.server.identity(net).unwrap().position, position);
        l.world.update_tree(&mut l.server, 3.);
        assert_eq!((step(&l), l.server.identity(net).unwrap().position), (Step::Present, position));
        assert_eq!(l.world.holidays.tree.as_ref().unwrap().wrapped, [true; 5]);
        assert!(l.world.layout.scene.check_sphere([position[0], position[1] + 1., position[2]], 0.05));
        l.world.update_tree(&mut l.server, 20.);
        assert_eq!(step(&l), Step::Leaving);
        l.world.update_tree(&mut l.server, 1.3);
        assert_eq!(step(&l), Step::Rest);
        // The only player was just visited: the first search forgets that.
        l.world.update_tree(&mut l.server, 60.);
        l.world.update_tree(&mut l.server, 10.);
        assert_eq!(step(&l), Step::Retry);
        l.world.update_tree(&mut l.server, 10.);
        assert!(matches!(step(&l), Step::Appearing(..)));
    }

    #[tokio::test]
    async fn scps_get_every_fifth_visit() {
        let (mut l, _) = christmas(2).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(b, Role::Scp173);
        l.server.identity_mut(b).unwrap().position = l.server.identity(a).unwrap().position;
        for (visits, target) in [(1, a), (4, a), (5, b), (6, a), (10, b)] {
            l.world.holidays.tree.as_mut().unwrap().manifestations = visits;
            assert_eq!(l.world.tree_target(&l.server).map(|t| t.0), Some(target), "{visits}");
        }
        // Zombies and flamingos are left alone.
        l.set_role(b, Role::Scp0492);
        l.set_role(a, Role::Flamingo);
        l.world.holidays.tree.as_mut().unwrap().manifestations = 5;
        assert!(l.world.tree_target(&l.server).is_none());
    }

    #[tokio::test]
    async fn boxes_open_once_and_give_an_item() {
        let (mut l, spot) = christmas(1).await;
        let a = l.players[0];
        let net = l.world.holidays.tree.as_ref().unwrap().net;
        l.world.move_tree(&mut l.server, spot, [0., 0., 0., 1.], 0);
        l.server.identity_mut(a).unwrap().position = spot;
        let count = |l: &Lobby| l.world.inventory(a).map_or(0, |i| i.items.len());
        let before = count(&l);
        // Nothing is wrapped before the tree prepares its gifts.
        assert!(l.world.interact_tree(&mut l.server, a, net, 0));
        assert_eq!(count(&l), before);
        l.world.prepare_gifts(&mut l.server);
        assert!(!l.world.interact_tree(&mut l.server, a, a, 0));
        l.world.interact_tree(&mut l.server, a, net, 0);
        assert!(!l.world.holidays.tree.as_ref().unwrap().wrapped[0]);
        // 0.7 seconds between boxes.
        l.world.interact_tree(&mut l.server, a, net, 1);
        assert!(l.world.holidays.tree.as_ref().unwrap().wrapped[1]);
        l.world.holidays.tree.as_mut().unwrap().cooldowns.clear();
        while count(&l) < 8 {
            l.world.server_add_item(&mut l.server, a, ItemType::Coin).unwrap();
        }
        l.world.interact_tree(&mut l.server, a, net, 1);
        assert!(l.world.holidays.tree.as_ref().unwrap().wrapped[1]);
    }

    #[test]
    fn rpc_hashes_match_the_original() {
        for (name, hash) in [
            (MOVE_TREE, 1984975944i32),
            (HIDE_TREE, 1400729660),
            (PLAY_DISAPPEAR, 295100853),
            (PLAY_TEAM_SPAWN, -1071699852),
            (SET_GIFT_STATE, -1695853183),
        ] {
            assert_eq!(function_hash(name), hash as u16, "{name}");
        }
    }
}
