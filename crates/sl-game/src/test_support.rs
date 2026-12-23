//! A live World and Server with connected, verified players for gameplay tests.
use crate::{
    roles::{PlayerRoleManager, RoleTypeId as Role, SpawnPoint},
    Game, World,
};
use rapier3d::prelude::Vector;
use sl_core::{ConnId, Server, RELIABLE};
use sl_netlib::{NetConfig, NetManager};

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
        Self {
            world,
            server,
            players,
        }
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
    /// Drop everything queued so far on every connection.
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
