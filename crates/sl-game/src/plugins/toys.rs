//! What plugins can do with toys.
use super::{
    facility::tint,
    items::turn,
    player::{finite, fit, point},
    Access,
};
use crate::{
    inventory::pickups::quaternion,
    layout::geometry::Pose,
    toys::{Kind, LightVars, Toy as State},
};
use sl_plugin::{
    api::*,
    math::{Quat, Vec3},
    types::*,
};

/// The CommandName of the prefab of a toy.
fn prefab(kind: &ToyKind) -> &'static str {
    match kind {
        ToyKind::Primitive { .. } => "PrimitiveObject",
        ToyKind::Light(_) => "LightSource",
        ToyKind::Text { .. } => "Text",
        ToyKind::Interactable { .. } => "Interactable",
        ToyKind::Speaker { .. } => "Speaker",
        ToyKind::Capybara { .. } => "Capybara",
        ToyKind::Target { model: TargetModel::Sport, .. } => "TargetSport",
        ToyKind::Target { model: TargetModel::Dboy, .. } => "TargetDBoy",
        ToyKind::Target { model: TargetModel::Binary, .. } => "TargetBinary",
        ToyKind::Camera { model: CameraModel::Lcz, .. } => "CameraLcz",
        ToyKind::Camera { model: CameraModel::Hcz, .. } => "CameraHcz",
        ToyKind::Camera { model: CameraModel::Ez, .. } => "CameraEz",
        ToyKind::Camera { model: CameraModel::EzArm, .. } => "CameraEzArm",
        ToyKind::Camera { model: CameraModel::Sz, .. } => "CameraSz",
    }
}
fn to_game(kind: ToyKind) -> Kind {
    match kind {
        ToyKind::Primitive { shape, color, flags } => {
            Kind::Primitive { shape: shape as i32, color: tint(Some(color)), flags: flags.0 }
        }
        ToyKind::Light(l) => Kind::Light(LightVars {
            intensity: finite(l.intensity),
            range: finite(l.range),
            color: tint(Some(l.color)),
            shadows: l.shadows as i32,
            strength: finite(l.shadow_strength),
            kind: l.kind as i32,
            shape: 0,
            spot: finite(l.spot_angle),
            inner: finite(l.inner_spot_angle),
        }),
        ToyKind::Text { text, size } => Kind::Text { size: size.map(finite), format: Some(fit(&text).to_owned()) },
        ToyKind::Interactable { shape, seconds, locked } => {
            Kind::Interactable { shape: shape as i32, duration: finite(seconds).max(0.), locked }
        }
        ToyKind::Speaker { controller, spatial, volume, min_distance, max_distance } => {
            let distance = [min_distance, max_distance].map(finite);
            Kind::Speaker { controller, spatial, volume: finite(volume), distance }
        }
        ToyKind::Capybara { collisions } => Kind::Capybara { collisions },
        ToyKind::Target { shared, .. } => Kind::Target { sync: shared },
        // The room and the id belong to the place of the camera.
        ToyKind::Camera { label, .. } => {
            Kind::Camera { label: fit(&label).to_owned(), room: None, constraints: Default::default(), id: 0 }
        }
    }
}
/// What the wire has as a number, like the shape of a primitive an admin typed in.
fn named<T: Copy + Default>(all: &[T], value: i32) -> T {
    usize::try_from(value).ok().and_then(|i| all.get(i).copied()).unwrap_or_default()
}

impl Access<'_> {
    fn toy(&self, t: Toy) -> Option<&State> {
        self.world.toy(t.0)
    }
}

impl ToyHost for Access<'_> {
    fn exists(&mut self, t: Toy) -> bool {
        self.toy(t).is_some()
    }
    fn position(&mut self, t: Toy) -> Vec3 {
        self.toy(t).map(|t| t.position.into()).unwrap_or_default()
    }
    fn set_position(&mut self, t: Toy, position: Vec3) {
        self.world.change_toy(self.srv, t.0, |t| t.position = point(position));
    }
    fn rotation(&mut self, t: Toy) -> Quat {
        self.toy(t).map(|t| t.rotation.into()).unwrap_or_default()
    }
    fn set_rotation(&mut self, t: Toy, rotation: Quat) {
        self.world.change_toy(self.srv, t.0, |t| t.rotation = turn(rotation));
    }
    fn scale(&mut self, t: Toy) -> Vec3 {
        self.toy(t).map(|t| t.scale.into()).unwrap_or_default()
    }
    fn set_scale(&mut self, t: Toy, scale: Vec3) {
        self.world.change_toy(self.srv, t.0, |t| t.scale = point(scale));
    }
    fn set_smoothing(&mut self, t: Toy, value: u8) {
        self.world.change_toy(self.srv, t.0, |t| t.smoothing = value);
    }
    fn kind(&mut self, t: Toy) -> Option<ToyKind> {
        let name = self.world.toy_name(t.0)?;
        Some(match &self.toy(t)?.kind {
            Kind::Primitive { shape, color, flags } => ToyKind::Primitive {
                shape: named(PrimitiveShape::ALL, *shape),
                color: (*color).into(),
                flags: PrimitiveFlags(flags & PrimitiveFlags::ALL.0),
            },
            Kind::Light(l) => ToyKind::Light(Light {
                kind: named(LightKind::ALL, l.kind),
                color: l.color.into(),
                intensity: l.intensity,
                range: l.range,
                shadows: named(LightShadows::ALL, l.shadows),
                shadow_strength: l.strength,
                spot_angle: l.spot,
                inner_spot_angle: l.inner,
            }),
            Kind::Target { sync } => ToyKind::Target {
                model: match name {
                    "TargetDBoy" => TargetModel::Dboy,
                    "TargetBinary" => TargetModel::Binary,
                    _ => TargetModel::Sport,
                },
                shared: *sync,
            },
            Kind::Interactable { shape, duration, locked } => {
                ToyKind::Interactable { shape: named(ColliderShape::ALL, *shape), seconds: *duration, locked: *locked }
            }
            Kind::Speaker { controller, spatial, volume, distance: [min_distance, max_distance] } => ToyKind::Speaker {
                controller: *controller,
                spatial: *spatial,
                volume: *volume,
                min_distance: *min_distance,
                max_distance: *max_distance,
            },
            Kind::Capybara { collisions } => ToyKind::Capybara { collisions: *collisions },
            Kind::Camera { label, .. } => ToyKind::Camera {
                model: match name {
                    "CameraHcz" => CameraModel::Hcz,
                    "CameraEz" => CameraModel::Ez,
                    "CameraEzArm" => CameraModel::EzArm,
                    "CameraSz" => CameraModel::Sz,
                    _ => CameraModel::Lcz,
                },
                label: label.clone(),
            },
            Kind::Text { size, format } => ToyKind::Text { text: format.clone().unwrap_or_default(), size: *size },
            Kind::Waypoint { .. } => return None,
        })
    }
    fn set_kind(&mut self, t: Toy, kind: ToyKind) {
        if self.world.toy_name(t.0) != Some(prefab(&kind)) {
            return;
        }
        self.world.change_toy(self.srv, t.0, |t| match (&mut t.kind, to_game(kind)) {
            (Kind::Camera { label, .. }, Kind::Camera { label: new, .. }) => *label = new,
            (old, new) => *old = new,
        });
    }
    fn destroy(&mut self, t: Toy) {
        if self.toy(t).is_some() {
            self.srv.destroy(t.0, self.world);
        }
    }
}

impl Access<'_> {
    pub(super) fn place(&mut self, id: u32, kind: ToyKind, position: Vec3, rotation: Quat, scale: Vec3) {
        self.srv.use_net_id(Some(id));
        let pose = Pose::from_parts(point(position).into(), quaternion(turn(rotation)));
        self.world.place_toy(self.srv, prefab(&kind), to_game(kind), pose, point(scale));
    }
}
