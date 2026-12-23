//! The Scp079KeyAbilityBase with DummyEmulationSupport and the camera
//! switches of a dummy.
use super::{World, CURRENT};
use crate::dummies::keys::{Key, Listener};
use sl_core::Server;

/// Scp079CurrentCameraSync.ClientSwitchTo: time to a room and to another zone.
const ROOM_TIME: f32 = 0.1;
const ZONE_TIME: f32 = 0.98;

impl World {
    /// Scp079KeyAbilityBase.Update and Scp079CurrentCameraSync.Update. The
    /// commands check IsReady again.
    pub(crate) fn update_dummy_computer(&mut self, srv: &mut Server, id: u32, class: &str, a: &mut Listener) {
        let key = match class {
            "Scp079BlackoutRoomAbility" => Key::Scp079Blackout,
            "Scp079LockdownRoomAbility" => Key::Scp079Lockdown,
            "Scp079TeslaAbility" => Key::Shoot,
            CURRENT => {
                let now = srv.local_time();
                if a.started.is_some_and(|start| now - start >= f64::from(a.delay)) {
                    a.started = None;
                    if let Some(camera) = a.line.take() {
                        self.dummy_send(srv, id, class, |_, w| {
                            w.write_u8(0);
                            w.write_u16(camera as u16);
                        });
                    }
                }
                return;
            }
            _ => return,
        };
        let lost = self.computers.get(&id).is_none_or(|pc| pc.lost(srv.local_time()));
        if a.keys.down(key) && !lost {
            self.dummy_send(srv, id, class, |_, _| {});
        }
    }

    /// Scp079CurrentCameraSync.ClientSwitchTo. The listener keeps _switchTarget
    /// in `line` and _targetSwitchTime in `delay`.
    pub(crate) fn switch_dummy_camera(&mut self, srv: &mut Server, id: u32, a: &mut Listener, camera: u16) {
        let (Some(from), Some(to)) = (self.computer_camera(id), self.layout.camera(camera)) else {
            return;
        };
        if a.started.is_some() {
            return;
        }
        let same = from.zone == to.zone;
        a.started = Some(srv.local_time());
        a.line = Some(camera.into());
        a.delay = if same { ROOM_TIME } else { ZONE_TIME };
        // ClientSwitchState.SwitchingRoom and SwitchingZone.
        self.dummy_send(srv, id, CURRENT, |_, w| {
            w.write_u8(if same { 1 } else { 2 });
            w.write_u16(camera);
        });
    }
}
