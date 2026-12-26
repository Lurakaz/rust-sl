//! Vectors, rotations and colours.
use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A position or a direction in the world, in metres. Y points up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
impl Vec3 {
    pub const ZERO: Self = Self::new(0., 0., 0.);
    pub const ONE: Self = Self::new(1., 1., 1.);
    pub const UP: Self = Self::new(0., 1., 0.);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }
    /// The same direction with length 1, or zero if there is no direction.
    pub fn normalized(self) -> Self {
        let length = self.length();
        if length > 1e-5 {
            self / length
        } else {
            Self::ZERO
        }
    }
    /// The point at `t` between two others: 0 is `self`, 1 is `other`.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}
impl From<[f32; 3]> for Vec3 {
    fn from([x, y, z]: [f32; 3]) -> Self {
        Self { x, y, z }
    }
}
impl From<Vec3> for [f32; 3] {
    fn from(v: Vec3) -> Self {
        [v.x, v.y, v.z]
    }
}
impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, f: f32) -> Self {
        Self::new(self.x * f, self.y * f, self.z * f)
    }
}
impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, f: f32) -> Self {
        Self::new(self.x / f, self.y / f, self.z / f)
    }
}
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}
impl SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

/// The rotation of an object, a unit quaternion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}
impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}
impl Quat {
    pub const IDENTITY: Self = Self { x: 0., y: 0., z: 0., w: 1. };

    /// A turn of `degrees` around `axis`.
    pub fn from_axis(axis: Vec3, degrees: f32) -> Self {
        let (s, c) = (degrees.to_radians() / 2.).sin_cos();
        let v = axis.normalized() * s;
        Self { x: v.x, y: v.y, z: v.z, w: c }
    }
    /// A turn around the vertical axis, like the yaw of a player.
    pub fn from_yaw(degrees: f32) -> Self {
        Self::from_axis(Vec3::UP, degrees)
    }
    /// Unity's `Quaternion.Euler`: degrees around Z, then X, then Y.
    pub fn from_euler(x: f32, y: f32, z: f32) -> Self {
        Self::from_yaw(y)
            * Self::from_axis(Vec3::new(1., 0., 0.), x)
            * Self::from_axis(Vec3::new(0., 0., 1.), z)
    }
    /// Turns a direction.
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let axis = Vec3::new(self.x, self.y, self.z);
        let t = axis.cross(v) * 2.;
        v + t * self.w + axis.cross(t)
    }
    /// Where something with this rotation points at.
    pub fn forward(self) -> Vec3 {
        self.rotate(Vec3::new(0., 0., 1.))
    }
}
impl Mul for Quat {
    type Output = Self;
    fn mul(self, b: Self) -> Self {
        Self {
            x: self.w * b.x + self.x * b.w + self.y * b.z - self.z * b.y,
            y: self.w * b.y - self.x * b.z + self.y * b.w + self.z * b.x,
            z: self.w * b.z + self.x * b.y - self.y * b.x + self.z * b.w,
            w: self.w * b.w - self.x * b.x - self.y * b.y - self.z * b.z,
        }
    }
}
impl From<[f32; 4]> for Quat {
    fn from([x, y, z, w]: [f32; 4]) -> Self {
        Self { x, y, z, w }
    }
}
impl From<Quat> for [f32; 4] {
    fn from(q: Quat) -> Self {
        [q.x, q.y, q.z, q.w]
    }
}

/// Where a player looks, in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// The turn around the vertical axis, from 0 to 360.
    pub yaw: f32,
    /// -88 looks straight up and 88 straight down.
    pub pitch: f32,
}
impl Look {
    pub const fn new(yaw: f32, pitch: f32) -> Self {
        Self { yaw, pitch }
    }
    /// The look from one point at another.
    pub fn at(from: Vec3, to: Vec3) -> Self {
        let d = to - from;
        Self {
            yaw: d.x.atan2(d.z).to_degrees().rem_euclid(360.),
            pitch: -d.y.atan2(d.x.hypot(d.z)).to_degrees(),
        }
    }
    pub fn direction(self) -> Vec3 {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        Vec3::new(sy * cp, -sp, cy * cp)
    }
}

/// Red, green, blue and opacity. 1 is full; lights and toys can go beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
impl Default for Color {
    fn default() -> Self {
        Self::WHITE
    }
}
impl Color {
    pub const WHITE: Self = Self::rgb(1., 1., 1.);
    pub const BLACK: Self = Self::rgb(0., 0., 0.);
    pub const RED: Self = Self::rgb(1., 0., 0.);
    pub const GREEN: Self = Self::rgb(0., 1., 0.);
    pub const BLUE: Self = Self::rgb(0., 0., 1.);
    pub const YELLOW: Self = Self::rgb(1., 0.92, 0.016);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::rgba(r, g, b, 1.)
    }
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
    /// Reads `#rrggbb` or `#rrggbbaa`, with or without the `#`.
    pub fn hex(text: &str) -> Option<Self> {
        let text = text.trim_start_matches('#');
        if !text.is_ascii() || !matches!(text.len(), 6 | 8) {
            return None;
        }
        let part = |i: usize| text.get(i..i + 2).map_or(Some(255), |t| u8::from_str_radix(t, 16).ok());
        let [r, g, b, a] = [part(0)?, part(2)?, part(4)?, part(6)?].map(|v| f32::from(v) / 255.);
        Some(Self { r, g, b, a })
    }
}
impl From<[f32; 4]> for Color {
    fn from([r, g, b, a]: [f32; 4]) -> Self {
        Self { r, g, b, a }
    }
}
impl From<Color> for [f32; 4] {
    fn from(c: Color) -> Self {
        [c.r, c.g, c.b, c.a]
    }
}

#[test]
fn looks_and_rotations_agree() {
    let close = |a: Vec3, b: Vec3| assert!(a.distance(b) < 1e-5, "{a:?} {b:?}");
    close(Quat::from_yaw(90.).forward(), Vec3::new(1., 0., 0.));
    close(Look::new(90., 0.).direction(), Vec3::new(1., 0., 0.));
    close(Quat::from_euler(30., 70., 0.).forward(), Look::new(70., 30.).direction());
    let look = Look::at(Vec3::ZERO, Vec3::new(1., 1., 0.));
    assert_eq!((look.yaw, look.pitch), (90., -45.));
}

#[test]
fn hex_colours() {
    assert_eq!(Color::hex("#ff0000"), Some(Color::RED));
    assert_eq!(Color::hex("00ff0000"), Some(Color::rgba(0., 1., 0., 0.)));
    assert_eq!(Color::hex("#ggg"), None);
    assert_eq!(Color::hex("ação12"), None);
}
