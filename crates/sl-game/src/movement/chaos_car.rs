//! DrivableChaosCar: the driver simulates the car and the server relays its
//! frames and clamped settings.
//! layout/surface.rs moves the third person car and its front bumper.
use super::World;
use crate::{roles::RoleTypeId as Role, subroutines::Recipients};
use sl_core::Server;
use sl_mirror::NetworkReader;

const SETTINGS: &str = "ChaosCarSettings";
/// ChaosCarFrame: Vector3, Quaternion, brake flag and steering angle.
const FRAME_BYTES: usize = 12 + 16 + 1 + 4;
/// ServerScaleRange, ServerMotorTorqueRange and ServerBrakeTorqueRange.
const RANGES: [(f32, f32); 3] = [(0.2, 2.), (0., 10000.), (0., 10000.)];

impl World {
    /// ServerProcessCmd of ChaosCarSynchronizer and ChaosCarSettings.
    pub(crate) fn chaos_car_input(&mut self, srv: &mut Server, id: u32, class: &str, r: &mut NetworkReader<'_>) {
        if !self.current_role(id).is_some_and(|r| r.role == Role::DrivableChaosCar) {
            return;
        }
        if class == SETTINGS {
            let Ok(free_flight) = r.read_bool() else { return };
            let mut values = [0.; 3];
            for (value, (min, max)) in values.iter_mut().zip(RANGES) {
                let Ok(raw) = r.read_f32() else { return };
                *value = raw.clamp(min, max);
            }
            self.scale_chaos_car(id, values[0]);
            self.server_send_rpc(srv, id, class, Recipients::Ready, |w| {
                w.write_bool(free_flight);
                for value in values {
                    w.write_f32(value);
                }
            });
        } else if let Ok(frame) = r.read_bytes(FRAME_BYTES) {
            let pose = std::array::from_fn(|i| f32::from_le_bytes(frame[i * 4..i * 4 + 4].try_into().unwrap()));
            self.queue_chaos_car_frame(id, srv.local_time(), pose);
            self.server_send_rpc(srv, id, class, Recipients::Ready, |w| w.write_bytes(frame));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        subroutines::{Received, MESSAGE},
        test_support::Lobby,
    };

    #[tokio::test]
    async fn frames_are_relayed_and_settings_clamped() {
        let mut l = Lobby::new(2, Default::default()).await;
        let (a, b) = (l.players[0], l.players[1]);
        l.set_role(a, Role::DrivableChaosCar);
        l.drain();
        let mut send = |class: &str, payload: Vec<u8>| {
            let index = l.world.subroutine_index(Role::DrivableChaosCar, class).unwrap();
            let msg = Received { index, target: 0, role: Role::DrivableChaosCar as i8, payload };
            l.world.process_subroutine(&mut l.server, a, msg);
            l.outgoing(b, MESSAGE).into_iter().map(|f| f[6..].to_vec()).collect::<Vec<_>>()
        };
        let frame: Vec<u8> = (0..33).collect();
        assert_eq!(send("ChaosCarSynchronizer", frame.clone())[0], frame);
        assert!(send("ChaosCarSynchronizer", frame[..20].to_vec()).is_empty());
        let settings = |values: [f32; 3]| {
            let mut out = vec![1];
            out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
            out
        };
        assert_eq!(send(SETTINGS, settings([9., -5., 1600.])), [settings([2., 0., 1600.])]);
    }
}
