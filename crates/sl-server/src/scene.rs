//! `NetworkSceneManagement.ServerSceneProgressSynchronizer` (server side).
use sl_core::{ConnId, Server};
use sl_mirror::{NetworkMessage, NetworkReader, NetworkWriter};

/// `ServerSceneProgressSynchronizer.ServerSceneMessage`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerSceneMessage {
    pub load_progress: u8,
}

impl<'a> NetworkMessage<'a> for ServerSceneMessage {
    const FULL_NAME: &'static str = "NetworkSceneManagement.ServerSceneProgressSynchronizer+ServerSceneMessage";
    fn write(&self, w: &mut NetworkWriter) -> sl_mirror::Result<()> {
        w.write_u8(self.load_progress);
        Ok(())
    }
    fn read(r: &mut NetworkReader<'a>) -> sl_mirror::Result<Self> {
        Ok(Self { load_progress: r.read_u8()? })
    }
}

/// `SendProgressCooldown`.
const COOLDOWN: f64 = 0.1f32 as f64;

#[derive(Default)]
pub struct SceneProgress {
    last_sent: Option<u8>,
    last_sent_time: f64,
    /// `NetworkManager.loadingSceneAsync.progress` while loading (0..1).
    pub loading: Option<f32>,
}

impl SceneProgress {
    /// `ServerCurLoadProgress`.
    pub fn current(&self, srv: &Server) -> u8 {
        match self.loading {
            Some(p) if srv.is_loading_scene => (p.clamp(0.0, 1.0) * 254.0) as u8,
            _ => u8::MAX,
        }
    }

    /// `ServerOnClientConnected` hook.
    pub fn on_connected(&self, srv: &mut Server, conn: ConnId) {
        let p = self.current(srv);
        srv.send(conn, &ServerSceneMessage { load_progress: p }, sl_core::RELIABLE);
    }

    /// `UpdateServer` (late update).
    pub fn update(&mut self, srv: &mut Server, realtime: f64) {
        if realtime - self.last_sent_time < COOLDOWN {
            return;
        }
        let p = self.current(srv);
        if self.last_sent != Some(p) {
            srv.send_to_all(&ServerSceneMessage { load_progress: p }, sl_core::RELIABLE, false);
            self.last_sent_time = realtime;
            self.last_sent = Some(p);
        }
    }
}
