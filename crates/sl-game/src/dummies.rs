//! NetworkManagerUtils.Dummies: DummyUtils, DummyNetworkConnection and PlayerFollower.
//!
//! A dummy is a regular player prefab owned by a transport-less connection. Its
//! synced user id is `ID_Dummy`, which every client maps to `ClientInstanceMode.Dummy`.
use crate::{
    join::Session,
    player,
    state::{NicknameSync, ServerRoles, Text},
    World,
};
use sl_core::Server;
use std::collections::{HashMap, HashSet};

mod actions;
pub(crate) mod keys;

/// `PlayerAuthenticationManager.DummyId`.
pub(crate) const DUMMY_ID: &str = "ID_Dummy";
/// PlayerFollower defaults.
const FOLLOW_MAX_DISTANCE: f32 = 20.;
const FOLLOW_MIN_DISTANCE: f32 = 1.75;
const FOLLOW_SPEED: f32 = 30.;

#[derive(Default)]
pub(crate) struct Dummies {
    /// Nickname for the player prefab being spawned (`MyNick` is set before Spawn).
    pub(crate) pending: Option<String>,
    /// Dummy -> followed hub (PlayerFollower component).
    pub(crate) followers: HashMap<u32, u32>,
    input: HashMap<u32, actions::Input>,
    /// Dummies whose subroutines were reset since their last update.
    reset: HashSet<u32>,
}

impl World {
    /// ResetObject of the subroutines of a role that a dummy left.
    pub(crate) fn reset_dummy_input(&mut self, id: u32) {
        if self.is_dummy(id) {
            self.dummies.reset.insert(id);
        }
    }

    pub(crate) fn dummy_left(&mut self, id: u32) {
        self.dummies.followers.remove(&id);
        self.dummies.input.remove(&id);
        self.dummies.reset.remove(&id);
    }

    pub(crate) fn is_dummy(&self, id: u32) -> bool {
        self.sessions.get(&id).is_some_and(|s| s.dummy)
    }

    pub(crate) fn dummy_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.dummy)
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// Initial SyncVars of a dummy hub, written before its spawn message.
    pub(crate) fn init_dummy(&mut self, n: u32, nickname: String) {
        self.edit::<NicknameSync>(n, 3, 8).nick = Text(Some(nickname));
        // OnStartClient: UserId = "ID_Dummy"; RefreshSyncedId keeps it unhashed for dummies.
        self.publish_id(n, DUMMY_ID.into());
        // ServerRoles.Start: SetGroup(DummyUtils.DummyGroup, byAdmin: true).
        let roles = self.edit::<ServerRoles>(n, 0, 3);
        roles.text = Text(Some("Dummy".into()));
        roles.color = Text(Some("pumpkin".into()));
    }

    /// `DummyUtils.SpawnDummy`.
    pub fn spawn_dummy(&mut self, srv: &mut Server, nickname: &str) -> Option<u32> {
        let conn = srv.add_dummy_connection();
        self.dummies.pending = Some(nickname.to_owned());
        let spawned = srv.add_player_for_connection(conn, player::identity(), self);
        self.dummies.pending = None;
        let Some(n) = spawned else {
            srv.remove_dummy_connection(conn);
            return None;
        };
        let mut session = Session::new(conn);
        session.user = Some(DUMMY_ID.into());
        session.dummy = true;
        self.sessions.insert(n, session);
        // RoleAssigner.CheckLateJoin runs when the instance mode becomes Dummy.
        self.late_join(srv, n);
        Some(n)
    }

    /// `NetworkServer.Destroy(dummy.gameObject)`. Returns false for non-dummies.
    pub fn destroy_dummy(&mut self, srv: &mut Server, n: u32) -> bool {
        let Some(conn) = self.sessions.get(&n).filter(|s| s.dummy).map(|s| s.conn) else {
            return false;
        };
        srv.destroy(n, self);
        srv.remove_dummy_connection(conn);
        true
    }

    /// `DummyUtils.DestroyAllDummies`. Returns the number destroyed.
    pub fn destroy_all_dummies(&mut self, srv: &mut Server) -> usize {
        let ids = self.dummy_ids();
        for &n in &ids {
            self.destroy_dummy(srv, n);
        }
        ids.len()
    }

    /// FollowDummyCommand: toggles a PlayerFollower on the dummy.
    pub(crate) fn toggle_follow(&mut self, dummy: u32, target: u32) {
        if self.dummies.followers.remove(&dummy).is_none() {
            self.dummies.followers.insert(dummy, target);
        }
    }

    /// `PlayerFollower.Update` for every follower.
    pub(crate) fn update_followers(&mut self, srv: &mut Server, dt: f32) {
        if self.dummies.followers.is_empty() {
            return;
        }
        let mut pairs: Vec<(u32, u32)> =
            self.dummies.followers.iter().map(|(&d, &t)| (d, t)).collect();
        pairs.sort_unstable();
        for (dummy, target) in pairs {
            let fpc = |id| self.sessions.contains_key(&id) && self.movement.active(id);
            let (Some(from), Some(to)) = (
                srv.identity(dummy).map(|i| i.position),
                srv.identity(target).map(|i| i.position),
            ) else {
                self.dummies.followers.remove(&dummy);
                continue;
            };
            if !fpc(dummy) || !fpc(target) {
                self.dummies.followers.remove(&dummy);
                continue;
            }
            let dir = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
            let distance = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
            if distance > FOLLOW_MAX_DISTANCE {
                self.override_position(srv, dummy, to);
            } else if distance >= FOLLOW_MIN_DISTANCE {
                let step = dt * FOLLOW_SPEED / distance;
                let next = std::array::from_fn(|i| from[i] + dir[i] * step);
                let yaw = dir[0].atan2(dir[2]).to_degrees();
                self.steer_dummy(dummy, next, yaw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        roles::RoleTypeId as Role, round::CommandSender, state::PlayerAuthenticationManager,
        test_support::Lobby, Game,
    };

    fn ra_command(l: &mut Lobby, name: &str, args: &str) -> (bool, String) {
        let args: Vec<&str> = args.split(' ').filter(|s| !s.is_empty()).collect();
        l.world
            .player_command(&mut l.server, CommandSender::Console, name, &args)
            .unwrap()
    }
    fn ra(l: &mut Lobby, args: &str) -> (bool, String) {
        ra_command(l, "dummy", args)
    }

    #[tokio::test]
    async fn spawn_sync_vars_and_connection() {
        let mut l = Lobby::new(1, Default::default()).await;
        let before = l.server.connection_count();
        let n = l.world.spawn_dummy(&mut l.server, "Bob").unwrap();
        let session = &l.world.sessions[&n];
        assert!(session.dummy);
        let conn = session.conn;
        assert_eq!(conn, 65535);
        let c = l.server.connection(conn).unwrap();
        assert!(c.dummy && c.is_ready && c.is_authenticated);
        assert_eq!(c.identity, Some(n));
        assert_eq!(l.server.identity(n).unwrap().owner(), Some(conn));
        // Dummies are not in NetworkServer.connections and observe nothing.
        assert_eq!(l.server.connection_count(), before);
        assert!(c.observing.is_empty());
        // Observed by the real player like any hub.
        assert!(l.server.identity(n).unwrap().is_observed_by(l.conn(l.players[0])));
        let nick = l.world.get::<crate::state::NicknameSync>(n, 3).unwrap();
        assert_eq!(nick.nick.0.as_deref(), Some("Bob"));
        let auth = l.world.get::<PlayerAuthenticationManager>(n, 7).unwrap();
        assert_eq!(auth.user_id.0.as_deref(), Some("ID_Dummy"));
        let roles = l.world.get::<crate::state::ServerRoles>(n, 0).unwrap();
        assert_eq!(roles.text.0.as_deref(), Some("Dummy"));
        assert_eq!(roles.color.0.as_deref(), Some("pumpkin"));
        assert!(l.world.player_id(n).is_some());
        // ReferenceHub.AllHubs includes dummies (idle mode, lobby counts).
        assert_eq!(l.world.hub_count(), 2);
        // Sends to a dummy are dropped.
        l.server.send_bytes(conn, &[1, 2, 3], 0);
        assert!(l.server.pop_outgoing(conn, 0).is_none());
        // Kicking does nothing (DummyNetworkConnection.Disconnect is empty).
        l.server.kick(conn, "x");
        assert!(l.server.connection(conn).is_some());
        let second = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        assert_eq!(l.world.sessions[&second].conn, 65534);
    }

    #[tokio::test]
    async fn forceclass() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.spawn_host(&mut l.server);
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        let id = l.world.player_id(n).unwrap();
        let (ok, reply) = ra_command(&mut l, "forceclass", &format!("{id}. 1"));
        assert!(ok, "{reply}");
        assert_eq!(l.world.current_role(n).unwrap().role, Role::ClassD);
        assert!(l.world.movement.active(n));
    }

    #[tokio::test]
    async fn idle_with_gravity() {
        let mut l = Lobby::new(1, Default::default()).await;
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, Role::ClassD);
        // A floor 2 m below the spawn point.
        let start = l.server.identity(n).unwrap().position;
        let scene = &mut l.world.layout.scene;
        scene.colliders.insert(
            rapier3d::prelude::ColliderBuilder::cuboid(4., 0.5, 4.)
                .translation([start[0], start[1] - 2.5, start[2]].into())
                .user_data(2), // PLAYER_SOLID
        );
        scene.queries.update(&scene.colliders);
        for _ in 0..150 {
            l.world.update_movement(&mut l.server, 0.02);
        }
        let end = l.server.identity(n).unwrap().position;
        // Idle: no horizontal drift; it fell and now stands on the floor.
        assert!((end[0] - start[0]).abs() < 0.01 && (end[2] - start[2]).abs() < 0.01);
        assert!(end[1] < start[1] - 1. && end[1] > start[1] - 2.1, "{start:?} {end:?}");
        assert!(l.world.motor_velocity(n).iter().all(|v| v.abs() < 0.5));
    }

    #[tokio::test]
    async fn position_messages_include_dummies() {
        let mut l = Lobby::new(1, Default::default()).await;
        let p = l.players[0];
        l.set_role(p, Role::ClassD);
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, Role::ClassD);
        l.drain();
        for _ in 0..10 {
            l.world.update_movement(&mut l.server, 0.05);
        }
        let messages = l.outgoing(p, crate::movement::POSITIONS);
        let dummy_id = l.world.player_id(n).unwrap() as u8;
        assert!(messages.iter().any(|m| m.contains(&dummy_id)));
    }

    #[tokio::test]
    async fn ra_spawn_list_destroy() {
        let mut l = Lobby::new(1, Default::default()).await;
        assert_eq!(
            ra(&mut l, ""),
            (
                false,
                "Please specify a valid subcommand (spawn/destroy/follow/action).".into()
            )
        );
        assert_eq!(ra(&mut l, "spawn Big Bob"), (true, "A dummy has been spawned.".into()));
        assert_eq!(ra(&mut l, "s"), (true, "A dummy has been spawned.".into()));
        let ids = l.world.dummy_ids();
        assert_eq!(ids.len(), 2);
        let nick = l.world.get::<crate::state::NicknameSync>(ids[0], 3).unwrap();
        assert_eq!(nick.nick.0.as_deref(), Some("Big Bob"));
        let (ok, list) = ra(&mut l, "list");
        assert!(ok && list.contains("Big Bob") && list.contains("Dummy"), "{list}");
        // Real players are not destroyed.
        let real = l.world.player_id(l.players[0]).unwrap();
        let first = l.world.player_id(ids[0]).unwrap();
        assert_eq!(
            ra(&mut l, &format!("destroy {real}.{first}")),
            (true, "Done! The request affected 1 dummy!".into())
        );
        assert!(l.world.sessions.contains_key(&l.players[0]));
        assert!(!l.world.sessions.contains_key(&ids[0]));
        assert!(l.server.connection(65535).is_none());
        assert_eq!(
            ra(&mut l, "destroy all"),
            (true, "All dummies have been destroyed.".into())
        );
        assert!(l.world.dummy_ids().is_empty());
        assert_eq!(
            ra(&mut l, "destroy"),
            (false, "You must specify a dummy to destroy.".into())
        );
        assert_eq!(
            ra(&mut l, "follow 1"),
            (false, "This command can only be executed by a physical player.".into())
        );
    }

    #[tokio::test]
    async fn ra_player_list_marks_dummies() {
        let mut l = Lobby::new(1, Default::default()).await;
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        let (list, _) = l.world.player_list(u64::MAX, "1 0 0").unwrap();
        let id = l.world.player_id(n).unwrap();
        assert!(
            list.contains(&format!("[<color=#fcba03>\u{1f4bb}</color>] <color={{RA_ClassColor}}>({id}) Dummy</color>")),
            "{list}"
        );
    }

    #[tokio::test]
    async fn follow_moves_towards_the_player() {
        let mut l = Lobby::new(1, Default::default()).await;
        let p = l.players[0];
        l.set_role(p, Role::ClassD);
        let n = l.world.spawn_dummy(&mut l.server, "Dummy").unwrap();
        l.set_role(n, Role::ClassD);
        let target = l.server.identity(p).unwrap().position;
        let near = [target[0] + 5., target[1], target[2]];
        assert!(l.world.override_position(&mut l.server, n, near));
        l.world.update_movement(&mut l.server, 0.02);
        let dist = |l: &Lobby| {
            let a = l.server.identity(n).unwrap().position;
            ((a[0] - target[0]).powi(2) + (a[2] - target[2]).powi(2)).sqrt()
        };
        let before = dist(&l);
        l.world.toggle_follow(n, p);
        // The motor chases the steered target at the role's movement speed.
        for _ in 0..25 {
            l.world.update_followers(&mut l.server, 0.02);
            l.world.update_movement(&mut l.server, 0.02);
        }
        assert!(dist(&l) < before - 1., "{} -> {}", before, dist(&l));
        l.world.toggle_follow(n, p);
        assert!(l.world.dummies.followers.is_empty());
    }

    #[tokio::test]
    async fn round_restart_destroys_dummies() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.spawn_dummy(&mut l.server, "A").unwrap();
        l.world.spawn_dummy(&mut l.server, "B").unwrap();
        l.world.server_restart_round(&mut l.server);
        assert!(l.world.dummy_ids().is_empty());
        assert!(l.server.connection(65535).is_none() && l.server.connection(65534).is_none());
        assert!(l.server.connection(1).is_some());
    }
}
