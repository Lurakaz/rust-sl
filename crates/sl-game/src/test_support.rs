//! A live World and Server with connected, verified players for gameplay tests.
use crate::{
    roles::{PlayerRoleManager, RoleTypeId as Role, SpawnPoint},
    Game, World,
};
use rapier3d::prelude::Vector;
use sl_core::{ConnId, Server, RELIABLE};
use sl_netlib::{NetConfig, NetManager};

/// The bans of a folder.
pub(crate) struct Store(pub sl_auth::bans::BanHandler);
impl crate::Moderation for Store {
    fn verified(&self) -> bool {
        true
    }
    fn bans(&self) -> Option<&sl_auth::bans::BanHandler> {
        Some(&self.0)
    }
    fn muted(&self, _: &str, _: bool) -> bool {
        false
    }
}

pub(crate) struct Lobby {
    pub world: World,
    pub server: Server,
    pub players: Vec<u32>,
}

impl Lobby {
    pub async fn new(count: usize, config: sl_config::GameConfig) -> Self {
        let (net, _events) = NetManager::start(NetConfig {
            port: 0,
            bind_v4: std::net::Ipv4Addr::LOCALHOST,
            bind_v6: None,
            ..Default::default()
        })
        .await
        .unwrap();
        let mut server = Server::new(net, Default::default());
        server.cfg.max_connections = server.cfg.max_connections.max(config.max_players as usize);
        let mut world = World::new(
            sl_config::GameConfig {
                online_mode: false,
                ..config
            },
            Default::default(),
            Default::default(),
        );
        world.layout = crate::layout::Layout::generate(1);
        let mut players = Vec::new();
        for peer in 0..count as i32 {
            server.on_transport_connected(peer, "127.0.0.1:2222".parse().unwrap(), &mut world);
            world.on_add_player(&mut server, peer + 1);
            players.push(server.connection(peer + 1).unwrap().identity.unwrap());
        }
        let mut lobby = Self { world, server, players };
        crate::plugins::tests::Spy::follow_test(&mut lobby);
        lobby
    }
    /// A lobby in the Christmas facility of a seed.
    pub async fn christmas(count: usize, seed: i32) -> Self {
        let mut l = Self::new(count, sl_config::GameConfig { spawn_protect_enabled: false, map_seed: seed, ..Default::default() }).await;
        l.world.holiday = crate::Holiday::Christmas;
        for id in l.world.hub_ids() {
            l.world.edit::<crate::state::PlayerEffectsController>(id, 2, 0).holiday = crate::Holiday::Christmas;
        }
        l.world.spawn_host(&mut l.server);
        l.server.begin_frame();
        l
    }
    pub fn conn(&self, id: u32) -> ConnId {
        self.world.sessions[&id].conn
    }
    pub fn set_role(&mut self, id: u32, role: Role) {
        self.world.server_set_role(
            &mut self.server,
            id,
            PlayerRoleManager {
                role,
                point: SpawnPoint {
                    waypoint: 32,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
    }
    /// Runs a [Command] of a hub as its client sends it.
    pub fn command(&mut self, id: u32, component: u8, name: &str, payload: &[u8]) {
        let conn = self.conn(id);
        let hash = sl_mirror::rpc::function_hash(name);
        self.world.on_command(&mut self.server, conn, id, component, hash, payload);
    }
    /// Handles a message as the client of `id` sends it.
    pub fn receive(&mut self, id: u32, name: &str, payload: &[u8]) {
        let conn = self.conn(id);
        let mut reader = sl_mirror::NetworkReader::new(payload);
        self.world.on_message(&mut self.server, conn, sl_mirror::message_id(name), &mut reader).unwrap();
    }
    /// InteractionCoordinator.CmdServerInteract on a networked interactable.
    pub fn interact(&mut self, id: u32, target: u32, collider: u8) {
        let mut payload = target.to_le_bytes().to_vec();
        payload.push(collider);
        let name = "System.Void Interactables.InteractionCoordinator::CmdServerInteract(Mirror.NetworkIdentity,System.Byte)";
        self.command(id, 18, name, &payload);
    }
    /// The FpcFromClientMessage of a client at a world position.
    pub fn walk(&mut self, id: u32, position: [f32; 3], state: u8, jump: bool) {
        let point = self.world.layout.relative(position, 0.).unwrap();
        let body = crate::movement::replay::client_message(point, state, jump);
        self.receive(id, "PlayerRoles.FirstPersonControl.NetworkMessages.FpcFromClientMessage", &body);
    }
    /// Puts the camera of a hub at `camera`, looking along the horizontal `dir`.
    pub fn look_along(&mut self, id: u32, camera: Vector<f32>, dir: Vector<f32>) {
        self.server.identity_mut(id).unwrap().position = camera.into();
        let yaw = dir.x.atan2(dir.z).to_degrees().rem_euclid(360.);
        self.world.aim_motor(id, yaw);
        let (at, _) = self.world.camera_pose(&self.server, id).unwrap();
        self.server.identity_mut(id).unwrap().position = (camera * 2. - at).into();
        let (at, rotation) = self.world.camera_pose(&self.server, id).unwrap();
        assert!((at - camera).norm() < 1e-3 && (rotation * Vector::z() - dir).norm() < 0.02);
    }
    /// Drop everything queued so far on every connection.
    pub fn drain(&mut self) {
        for &id in &self.players {
            let conn = self.conn(id);
            while self.server.pop_outgoing(conn, RELIABLE).is_some() {}
        }
    }
    /// Messages of one type queued for a player.
    pub fn outgoing(&mut self, id: u32, name: &str) -> Vec<Vec<u8>> {
        let conn = self.conn(id);
        crate::movement::tests::outgoing(&mut self.server, conn, name)
    }
}
impl Drop for Lobby {
    fn drop(&mut self) {
        self.server.net().stop();
    }
}
