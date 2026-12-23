//! MapGeneration.Spawnables.AudioLog: the recordings played by a button.
use crate::World;
use sl_core::{Server, RELIABLE};
use sl_mirror::{rpc::function_hash, NetworkWriter};

const PLAY_RPC: &str = "System.Void MapGeneration.Spawnables.AudioLog::RpcPlayLog(System.Single)";
/// AudioLog.BaseCooldown.
const COOLDOWN: f64 = 3.;

pub(crate) struct AudioLog {
    net: u32,
    component: u8,
    /// Verification points by collider id.
    colliders: Vec<(u8, [f32; 3])>,
    /// _clipSkipSeconds.
    skip: f32,
    /// ClipDuration.
    duration: f32,
    /// _triggerTimestamp: when the clip ends.
    ends: f64,
}
impl AudioLog {
    pub(crate) fn new(net: u32, component: usize, colliders: Vec<(u8, [f32; 3])>, [skip, length]: [f32; 2]) -> Self {
        // NetworkTime never reaches _triggerTimestamp + 3 before the first use.
        AudioLog { net, component: component as u8, colliders, skip, duration: length - skip, ends: f64::NEG_INFINITY }
    }
    /// IsPlaying: the AudioSource never plays on the server.
    fn playing(&self, now: f64) -> bool {
        self.ends + COOLDOWN > now
    }
    fn play(&self, srv: &mut Server, time: f32) {
        let mut w = NetworkWriter::with_capacity(4);
        w.write_f32(time);
        srv.send_rpc(self.net, self.component, function_hash(PLAY_RPC), w.as_slice(), RELIABLE, true);
    }
}

impl World {
    /// AudioLog.ServerInteract.
    pub(crate) fn interact_audio_log(&mut self, srv: &mut Server, player: u32, net: u32, collider: u8) -> bool {
        let Some(i) = self.audio_logs.iter().position(|log| log.net == net) else {
            return false;
        };
        let point = self.audio_logs[i].colliders.iter().rev().find(|c| c.0 == collider).map(|c| c.1);
        if point.is_some_and(|p| self.verify_facility_interaction(srv, player, p)) {
            let now = srv.local_time();
            let log = &mut self.audio_logs[i];
            if !log.playing(now) {
                log.ends = now + f64::from(log.duration);
                log.play(srv, log.skip);
            }
        }
        true
    }

    /// AudioLog.ServerSyncClip (ReferenceHub.OnPlayerAdded).
    pub(crate) fn sync_audio_logs(&self, srv: &mut Server) {
        let now = srv.local_time();
        for log in self.audio_logs.iter().filter(|log| log.playing(now)) {
            let elapsed = (now - (log.ends - f64::from(log.duration))) as f32;
            if elapsed < log.duration {
                log.play(srv, elapsed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roles::RoleTypeId, test_support::Lobby};

    #[tokio::test]
    async fn a_log_plays_once_until_it_ends_and_resyncs_new_players() {
        assert_eq!(function_hash(PLAY_RPC), 1831593247u32 as u16);
        let mut l = Lobby::new(1, Default::default()).await;
        let a = l.players[0];
        l.world.generate_layout(&mut l.server, 1);
        assert!(l.world.audio_logs.len() >= 2);
        l.set_role(a, RoleTypeId::ClassD);
        l.server.begin_frame();
        let (net, point) = (l.world.audio_logs[0].net, l.world.audio_logs[0].colliders[0].1);
        // Out of reach, the log is found but does not play.
        assert!(l.world.interact_audio_log(&mut l.server, a, net, 0));
        assert_eq!(l.world.audio_logs[0].ends, f64::NEG_INFINITY);
        l.server.identity_mut(a).unwrap().position = point;
        assert!(l.world.interact_audio_log(&mut l.server, a, net, 0));
        let ends = l.world.audio_logs[0].ends;
        let duration = f64::from(l.world.audio_logs[0].duration);
        assert!(duration > 20. && (ends - l.server.local_time() - duration).abs() < 1e-6);
        l.server.begin_frame();
        assert!(l.world.interact_audio_log(&mut l.server, a, net, 0));
        assert_eq!(l.world.audio_logs[0].ends, ends);
        // It can start again three seconds after the end.
        let log = &l.world.audio_logs[0];
        assert!(log.playing(ends + 2.9) && !log.playing(ends + 3.1));
        assert!(!l.world.interact_audio_log(&mut l.server, a, u32::MAX, 0));
    }
}
