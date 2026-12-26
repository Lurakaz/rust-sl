//! RoomLightController. A blackout replaces the old timeout, including when
//! the new duration is shorter or the lights are already out.
use super::{room_coords, Part, Spawn, Vec3, World};
use crate::state::RoomLight;
use rapier3d::prelude::Point;
use sl_mirror::NetworkReader;

const ZONES: [&str; 6] = [
    "None",
    "LightContainment",
    "HeavyContainment",
    "Entrance",
    "Surface",
    "Other",
];

pub(super) struct Controller {
    net: u32,
    component: usize,
    room: usize,
    height: f32,
    position: Vec3,
    prevent_blackouts: bool,
    remaining: f32,
}

impl RoomLight {
    pub(super) fn from_prefab(part: &Part) -> Self {
        let mut r = NetworkReader::new(&part.initial);
        Self {
            enabled: r.read_bool().unwrap(),
            color: r.read_vector4().unwrap(),
            intensity: r.read_f32().unwrap(),
        }
    }
}

impl World {
    pub(super) fn bind_light(&mut self, net: u32, component: usize, part: &Part, spawn: &Spawn) {
        let origin = spawn.room_pose.translation.vector.into();
        let room = self.layout.room_coords[&room_coords(origin)];
        let height = origin[1] + part.pose.expect("light transform").0[1];
        self.layout.lights.push(Controller {
            net,
            component,
            room,
            height,
            position: (spawn.room_pose * Point::from(part.pose.expect("light transform").0)).into(),
            prevent_blackouts: part.prevent_blackouts,
            remaining: 0.,
        });
    }

    fn flicker_light(&mut self, i: usize, duration: f32) {
        let light = &mut self.layout.lights[i];
        let was_on = light.remaining <= 0.;
        light.remaining = duration.max(0.);
        let enabled = light.remaining <= 0.;
        if enabled != was_on {
            let (n, c) = (light.net, light.component);
            self.edit::<RoomLight>(n, c, 1).enabled = enabled;
        }
    }

    pub(super) fn dim_surface(&mut self) {
        let Some(surface) = self.layout.rooms.iter().position(|r| r.zone == 4) else {
            return;
        };
        for i in 0..self.layout.lights.len() {
            let l = &self.layout.lights[i];
            if l.room == surface {
                let (net, component) = (l.net, l.component);
                self.flicker_light(i, 0.1);
                self.edit::<RoomLight>(net, component, 4).intensity = 0.5;
            }
        }
    }

    pub(crate) fn update_lights(&mut self, dt: f32) {
        for i in 0..self.layout.lights.len() {
            let remaining = self.layout.lights[i].remaining;
            if remaining > 0. {
                self.flicker_light(i, remaining - dt);
            }
        }
    }

    /// Scp079BlackoutRoomAbility checks PreventBlackouts. OverchargeCommand
    /// and the emergency generator bypass this per-room restriction.
    pub fn blackout_room(&mut self, position: Vec3, duration: f32) -> bool {
        let Some(room) = self.layout.room_at(position) else {
            return false;
        };
        self.blackout_controllers(room, |_| duration)
    }

    /// SCP-2176 shortens an existing blackout independently on each controller.
    pub(crate) fn shatter_lights(&mut self, room: usize, duration: f32) {
        self.blackout_controllers(room, |on| if on { duration } else { 0.1 });
    }

    fn blackout_controllers(&mut self, room: usize, duration: impl Fn(bool) -> f32) -> bool {
        let mut applied = false;
        for i in 0..self.layout.lights.len() {
            let l = &self.layout.lights[i];
            if l.room == room && !l.prevent_blackouts {
                self.flicker_light(i, duration(l.remaining <= 0.));
                applied = true;
            }
        }
        applied
    }

    /// ChargeFireModeModule.ServerExplode skips controllers that are already out.
    pub(crate) fn overcharge_lights(&mut self, room: usize, duration: f32) {
        for i in 0..self.layout.lights.len() {
            let l = &self.layout.lights[i];
            if l.room == room && !l.prevent_blackouts && l.remaining <= 0. {
                self.flicker_light(i, duration);
            }
        }
    }

    /// RoomLightController.ServerFlickerLights on every controller of a zone.
    pub(crate) fn flicker_zone(&mut self, zone: u8, duration: f32) {
        for i in 0..self.layout.lights.len() {
            if self.layout.rooms[self.layout.lights[i].room].zone == zone {
                self.flicker_light(i, duration);
            }
        }
    }

    /// RoomIdentifier.GetClosestLightController.
    pub(crate) fn closest_light(&self, room: usize, position: Vec3) -> Option<usize> {
        let distance = |l: &Controller| (Point::from(l.position) - Point::from(position)).norm_squared();
        let lights = self.layout.lights.iter().enumerate().filter(|(_, l)| l.room == room);
        lights.min_by(|a, b| distance(a.1).total_cmp(&distance(b.1))).map(|(i, _)| i)
    }

    pub(crate) fn light_count(&self) -> usize {
        self.layout.lights.len()
    }
    pub(crate) fn light_color(&self, i: usize) -> [f32; 4] {
        let l = &self.layout.lights[i];
        self.get::<RoomLight>(l.net, l.component).map_or([0.; 4], |l| l.color)
    }
    /// RoomLightController.OverrideColor.
    pub(crate) fn set_light_color(&mut self, i: usize, color: [f32; 4]) {
        let l = &self.layout.lights[i];
        self.edit::<RoomLight>(l.net, l.component, 2).color = color;
    }

    /// Scp079BlackoutRoomAbility.RefreshCurrentController: the first
    /// RoomLightController of the room within 50 m of the camera height that
    /// allows blackouts.
    pub(crate) fn blackout_controller(&self, room: usize, height: f32) -> Option<usize> {
        self.layout
            .lights
            .iter()
            .position(|l| l.room == room && !l.prevent_blackouts && (height - l.height).abs() <= 50.)
    }

    /// The controller's NetworkBehaviour, room and RoomLightController.LightsEnabled.
    pub(crate) fn light_info(&self, i: usize) -> (sl_mirror::NetworkBehaviourRef, usize, bool) {
        let l = &self.layout.lights[i];
        let reference = sl_mirror::NetworkBehaviourRef {
            net_id: l.net,
            component_index: l.component as u8,
        };
        (reference, l.room, l.remaining <= 0.)
    }

    /// RoomLightController.ServerFlickerLights.
    pub(crate) fn flicker_controller(&mut self, i: usize, duration: f32) {
        self.flicker_light(i, duration);
    }

    /// Scp079BlackoutZoneAbility: ServerFlickerLights on every controller of
    /// the zone that allows blackouts.
    pub(crate) fn blackout_zone(&mut self, zone: u8, duration: f32) {
        for i in 0..self.layout.lights.len() {
            let l = &self.layout.lights[i];
            if self.layout.rooms[l.room].zone == zone && !l.prevent_blackouts {
                self.flicker_light(i, duration);
            }
        }
    }

    pub fn is_in_darkened_room(&self, position: Vec3) -> bool {
        self.layout.room_at(position).is_some_and(|room| {
            self.layout.lights.iter().any(|l| {
                l.room == room && l.remaining > 0. && (l.height - position[1]).abs() <= 50.
            })
        })
    }

    pub(crate) fn overcharge(&mut self, name: &str, args: &[&str]) -> Result<String, String> {
        let Some(&first) = args.first() else {
            return Err(format!("To use this, type at least 1 argument(s)! (some parameters are missing)\nUsage: {name} Zone ID Duration"));
        };
        let seconds = args
            .get(1)
            .copied()
            .unwrap_or(first)
            .parse::<f32>()
            .ok()
            .filter(|d| d.is_finite())
            .ok_or("Specified duration is invalid.")?;
        let zone = if args.len() > 1 {
            first
                .parse::<i32>()
                .ok()
                .or_else(|| {
                    ZONES
                        .iter()
                        .position(|z| z.eq_ignore_ascii_case(first))
                        .map(|i| i as i32)
                })
                .ok_or("Specified zone is invalid.")?
        } else {
            0
        };
        for i in 0..self.layout.lights.len() {
            let room = &self.layout.rooms[self.layout.lights[i].room];
            if zone == 0 || i32::from(room.zone) == zone {
                self.flicker_light(i, seconds);
            }
        }
        let target = match zone {
            0 => "the facility".to_owned(),
            _ => ZONES
                .get(zone as usize)
                .map_or_else(|| zone.to_string(), |s| s.to_string()),
        };
        Ok(format!(
            "Turned off lights in {target} for {seconds} seconds."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{test_support::Lobby, world::Behaviour};
    use sl_mirror::NetworkWriter;

    #[test]
    fn light_initial_and_color_intensity_masks() {
        let l = RoomLight {
            enabled: true,
            color: [0.1, 0.2, 0.3, 1.],
            intensity: 0.5,
        };
        let mut w = NetworkWriter::new();
        l.serialize(&mut w, true, 0).unwrap();
        assert_eq!(w.as_slice().len(), 21);
        assert_eq!(w.as_slice()[0], 1);
        let mut d = NetworkWriter::new();
        l.serialize(&mut d, false, 6).unwrap();
        assert_eq!(&d.as_slice()[..8], &6u64.to_le_bytes());
        assert_eq!(&d.as_slice()[8..], &w.as_slice()[1..]);
    }

    #[tokio::test]
    async fn overcharge_filters_zones_and_replaces_or_cancels_timers() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let w = &mut l.world;
        let pos = |zone| {
            let light = w
                .layout
                .lights
                .iter()
                .find(|l| w.layout.rooms[l.room].zone == zone)
                .unwrap();
            w.layout.rooms[light.room].position
        };
        let (light, heavy) = (pos(1), pos(2));
        assert_eq!(
            w.overcharge("blackout", &["heavycontainment", "30"])
                .unwrap(),
            "Turned off lights in HeavyContainment for 30 seconds."
        );
        assert!(w.is_in_darkened_room(heavy));
        assert!(!w.is_in_darkened_room(light));
        w.overcharge("flicker", &["2", "0.25"]).unwrap();
        w.update_lights(0.125);
        assert!(w.is_in_darkened_room(heavy));
        w.update_lights(0.125);
        assert!(!w.is_in_darkened_room(heavy));
        w.overcharge("overcharge", &["60"]).unwrap();
        assert!(w.is_in_darkened_room(light));
        w.overcharge("overcharge", &["0"]).unwrap();
        assert!(!w.is_in_darkened_room(light));
        assert!(w.overcharge("flicker", &["nozone", "1"]).is_err());
        assert!(w.overcharge("flicker", &["Surface", "bad"]).is_err());
    }
}
