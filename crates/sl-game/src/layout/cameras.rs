//! MapGenerationPhase.ParentRoomRegistration. IDs are one-based and shared
//! by all active Scp079InteractableBase instances, including speakers.
use crate::HashMap;
use super::{room_coords, Layout, Vec3};
use serde::Deserialize;
use std::{borrow::Cow, sync::OnceLock};

#[derive(Deserialize, Copy, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Speaker,
    Camera,
    Default,
    Intercom,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub room: usize,
    pub position: Vec3,
    pub zone: u8,
    pub coords: [i32; 3],
}
#[derive(Default)]
pub(super) struct Cameras {
    ordered: Vec<(Kind, Camera)>,
    /// Scp079Camera.Label, in the order of `ordered`.
    labels: Vec<Cow<'static, str>>,
    pub(super) intercom: Option<Vec3>,
}
impl Layout {
    pub(super) fn register_cameras(&mut self) {
        type Anchors = HashMap<u32, Vec<(Kind, Vec3, String)>>;
        static DATA: OnceLock<Anchors> = OnceLock::new();
        let anchors = DATA.get_or_init(|| {
            serde_json::from_str(include_str!("../../../../data/cameras.json")).unwrap()
        });
        for (index, room) in self.rooms.iter().enumerate() {
            for (kind, local, label) in anchors.get(&room.key).into_iter().flatten() {
                let (kind, position) = (*kind, room.world(*local));
                if kind == Kind::Intercom {
                    self.cameras.intercom = Some(position);
                    continue;
                }
                let owner = self.room_at(position).unwrap_or(index);
                let parent = &self.rooms[owner];
                let camera = Camera {
                    room: owner,
                    position,
                    zone: parent.zone,
                    coords: room_coords(parent.position),
                };
                // Mathf.Approximately is not transitive. Mirror the game's
                // insertion pass instead of feeding it to a total-order sort.
                let at = self
                    .cameras
                    .ordered
                    .iter()
                    .position(|(_, other)| camera.precedes(*other))
                    .unwrap_or(self.cameras.ordered.len());
                self.cameras.ordered.insert(at, (kind, camera));
                self.cameras.labels.insert(at, label.as_str().into());
            }
        }
    }
    pub(crate) fn camera(&self, id: u16) -> Option<Camera> {
        let &(kind, cam) = self.cameras.ordered.get(usize::from(id.checked_sub(1)?))?;
        (kind != Kind::Speaker).then_some(cam)
    }
    /// Scp079CameraToy.OnStartServer: a new last SyncId, in the toy's room or
    /// the one whose origin is closest.
    pub(crate) fn add_camera(&mut self, position: Vec3, label: Cow<'static, str>) -> (u16, usize) {
        let closest = |r: &super::Placed| super::distance2(r.position, position);
        let nearest = || {
            let rooms = self.rooms.iter().enumerate();
            rooms.min_by(|a, b| closest(a.1).total_cmp(&closest(b.1))).map_or(0, |r| r.0)
        };
        let room = self.room_at(position).unwrap_or_else(nearest);
        let (zone, origin) = self.room_info(room);
        let camera = Camera { room, position, zone, coords: room_coords(origin) };
        self.cameras.ordered.push((Kind::Camera, camera));
        self.cameras.labels.push(label);
        (self.cameras.ordered.len() as u16, room)
    }
    /// Scp079CameraToy.Label and the transform of its camera.
    pub(crate) fn change_camera(&mut self, id: u16, position: Vec3, label: &str) {
        let Some(i) = usize::from(id).checked_sub(1).filter(|i| *i < self.cameras.ordered.len()) else { return };
        self.cameras.ordered[i].1.position = position;
        if self.cameras.labels[i] != label {
            self.cameras.labels[i] = label.to_owned().into();
        }
    }
    /// Scp079InteractableBase.OnDestroy keeps the emptied SyncId.
    pub(crate) fn remove_camera(&mut self, id: u16) {
        if let Some(slot) = usize::from(id).checked_sub(1).and_then(|i| self.cameras.ordered.get_mut(i)) {
            slot.0 = Kind::Speaker;
        }
    }
    /// Label and SyncId of every Scp079Camera.
    pub(crate) fn camera_labels(&self) -> impl Iterator<Item = (&str, u16)> + '_ {
        let list = self.cameras.ordered.iter().zip(&self.cameras.labels).enumerate();
        list.filter(|(_, (c, _))| c.0 != Kind::Speaker).map(|(i, (_, label))| (&**label, i as u16 + 1))
    }
    pub(crate) fn first_camera(&self, surface: bool) -> u16 {
        let list = &self.cameras.ordered;
        list.iter()
            .position(|(kind, cam)| {
                if surface {
                    cam.zone == 4 && *kind != Kind::Speaker
                } else {
                    *kind == Kind::Default
                }
            })
            .or_else(|| list.iter().position(|(kind, _)| *kind != Kind::Speaker))
            .map_or(0, |i| i as u16 + 1)
    }
    /// Scp079Camera.TryGetClosestCamera among the cameras of a room.
    pub(crate) fn closest_camera(&self, position: Vec3, room: usize) -> Option<u16> {
        let mut best = None;
        let mut distance = f32::MAX;
        for (i, (kind, cam)) in self.cameras.ordered.iter().enumerate() {
            let d = super::distance2(cam.position, position);
            if *kind != Kind::Speaker && cam.room == room && d <= distance {
                (best, distance) = (Some(i as u16 + 1), d);
            }
        }
        best
    }
    #[cfg(test)]
    pub(crate) fn intercom_position(&self) -> Option<Vec3> {
        self.cameras.intercom
    }
    pub(crate) fn intercom_in_range(&self, pos: Vec3) -> bool {
        self.cameras
            .intercom
            .is_some_and(|p| super::distance2(pos, p) < 5.3 * 5.3)
    }
}

impl Camera {
    fn precedes(self, other: Self) -> bool {
        for (x, y) in self.position.into_iter().zip(other.position) {
            if x != y && (x - y).abs() >= 1e-6 * x.abs().max(y.abs()) {
                return x < y;
            }
        }
        false
    }
    pub(crate) fn cost(self, target: Self) -> f32 {
        let [x, y, z] = std::array::from_fn(|i| self.position[i] - target.position[i]);
        let horizontal = ((x * x + z * z).sqrt() * 0.16).ceil();
        let same_floor = y.abs() < 60.;
        let base = if same_floor { horizontal } else { 5. };
        if self.zone != target.zone {
            // ZoneQueue is Surface, Entrance, Heavy, Light.
            return base + 10. + 20. * f32::from(self.zone.abs_diff(target.zone) - 1);
        }
        let adjacent = self
            .coords
            .into_iter()
            .zip(target.coords)
            .map(|(a, b)| (a - b).pow(2))
            .sum::<i32>()
            <= 1;
        match (same_floor, adjacent) {
            (true, true) => 0.,
            (false, false) => base + horizontal,
            _ => base,
        }
    }
}
