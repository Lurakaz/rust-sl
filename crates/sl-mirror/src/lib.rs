//! Wire codecs for Mirror's NetworkReader, NetworkWriter and network protocol.
#![forbid(unsafe_code)]

pub mod batching;
pub mod compression;
pub mod messages;
pub mod reader;
pub mod rpc;
pub mod sync;
pub mod writer;

pub use batching::{Batcher, Unbatcher};
pub use messages::{message_id, stable_hash, NetworkMessage};
pub use reader::NetworkReader;
pub use writer::NetworkWriter;

pub const ALLOCATION_LIMIT: usize = 16_777_216;
pub const MAX_STRING_LENGTH: usize = 65_534;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Eof { needed: usize, remaining: usize },
    InvalidUtf8,
    LengthLimit,
    Invalid(&'static str),
    ComponentSize { safety: u8, consumed: usize },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Eof { needed, remaining } => write!(f, "need {needed} bytes, have {remaining}"),
            Self::InvalidUtf8 => f.write_str("invalid UTF-8"),
            Self::LengthLimit => f.write_str("Mirror length limit exceeded"),
            Self::Invalid(reason) => f.write_str(reason),
            Self::ComponentSize { safety, consumed } => write!(
                f,
                "component safety byte {safety} disagrees with {consumed} bytes read"
            ),
        }
    }
}
impl std::error::Error for Error {}

pub type Vector2 = [f32; 2];
pub type Vector3 = [f32; 3];
pub type Vector4 = [f32; 4];
pub type Vector2Int = [i32; 2];
pub type Vector3Int = [i32; 3];
pub type Vector3Long = [i64; 3];
/// x, y, z, w
pub type Quaternion = Vector4;
pub type Color = Vector4;
pub type Color32 = [u8; 4];
/// Four columns, each in row order.
pub type Matrix4x4 = [Vector4; 4];
/// Bytes in canonical UUID text order. The codec swaps the first three fields.
pub type Guid = [u8; 16];

fn swap_guid_fields(mut guid: Guid) -> Guid {
    guid[..4].reverse();
    guid[4..6].reverse();
    guid[6..8].reverse();
    guid
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkBehaviourRef {
    pub net_id: u32,
    pub component_index: u8,
}

/// Raw System.Decimal memory order (different from decimal.GetBits()).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    pub flags: u32,
    pub hi: u32,
    pub lo: u32,
    pub mid: u32,
}

/// OLE Automation days since 1899-12-30. The wire format carries no DateTimeKind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DateTime(f64);
impl DateTime {
    const DAY_MS: i64 = 86_400_000;
    const EPOCH: i64 = 599_264_352_000_000_000;
    const MAX_TICKS: i64 = 3_155_378_975_999_999_999;

    pub fn from_oa_date(days: f64) -> Result<Self> {
        if days > -657435.0 && days < 2958466.0 {
            let date = Self(days);
            if date.ticks() <= Self::MAX_TICKS {
                return Ok(date);
            }
        }
        Err(Error::Invalid("invalid OLE Automation date"))
    }
    pub fn oa_date(self) -> f64 {
        self.0
    }
    /// System.DateTime ticks since 0001-01-01. Negative OA fractions are time of day.
    pub fn ticks(self) -> i64 {
        let mut ms = (self.0 * Self::DAY_MS as f64).round() as i64;
        if ms < 0 {
            ms -= 2 * (ms % Self::DAY_MS)
        }
        Self::EPOCH + ms * 10000
    }
    pub fn from_ticks(mut ticks: i64) -> Result<Self> {
        if ticks == 0 {
            return Ok(Self(0.0));
        }
        if (0..Self::DAY_MS * 10000).contains(&ticks) {
            ticks += Self::EPOCH
        }
        if !(31_241_376_000_000_000..=Self::MAX_TICKS).contains(&ticks) {
            return Err(Error::Invalid("DateTime outside OLE Automation range"));
        }
        let mut ms = (ticks - Self::EPOCH) / 10000;
        let fraction = ms % Self::DAY_MS;
        if fraction < 0 {
            ms -= 2 * (Self::DAY_MS + fraction)
        }
        Ok(Self(ms as f64 / Self::DAY_MS as f64))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Texture2D<'a> {
    pub width: i16,
    pub height: i16,
    /// Packed Color32 pixels (RGBA).
    pub pixels: &'a [u8],
}
fn pixel_count(width: i16, height: i16) -> Result<usize> {
    if width < 0 || height < 0 {
        return Err(Error::Invalid("negative texture size"));
    }
    let n = width as usize * height as usize;
    if n > ALLOCATION_LIMIT {
        return Err(Error::LengthLimit);
    }
    Ok(n)
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite<'a> {
    pub texture: Texture2D<'a>,
    pub rect: Rect,
    pub pivot: Vector2,
}

/// Element codec for generic arrays, lists and sync collections.
pub trait WireWrite {
    fn write_to(&self, writer: &mut NetworkWriter) -> Result<()>;
}
pub trait WireRead<'a>: Sized {
    fn read_from(reader: &mut NetworkReader<'a>) -> Result<Self>;
}

// Exactly these value types support the one-byte Nullable<T> presence flag.
// References, strings and arrays have their own null sentinels.
macro_rules! primitive {
    ($($ty:ty => $write:ident, $read:ident;)*) => {$(
        impl WireWrite for $ty {
            fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
                w.$write(*self);
                Ok(())
            }
        }
        impl<'a> WireRead<'a> for $ty {
            fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
                r.$read()
            }
        }
        impl WireWrite for Option<$ty> {
            fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
                w.write_nullable(*self)
            }
        }
        impl<'a> WireRead<'a> for Option<$ty> {
            fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
                r.read_nullable()
            }
        }
    )*}
}
primitive! {
    u8 => write_u8, read_u8;
    i8 => write_i8, read_i8;
    u16 => write_u16, read_u16;
    i16 => write_i16, read_i16;
    u32 => write_u32, read_u32;
    i32 => write_i32, read_i32;
    u64 => write_u64, read_u64;
    i64 => write_i64, read_i64;
    f32 => write_f32, read_f32;
    f64 => write_f64, read_f64;
    bool => write_bool, read_bool;
    DateTime => write_date_time, read_date_time;
    Decimal => write_decimal, read_decimal;
    Guid => write_guid, read_guid;
    Vector2 => write_vector2, read_vector2;
    Vector3 => write_vector3, read_vector3;
    Vector4 => write_vector4, read_vector4;
    Vector2Int => write_vector2_int, read_vector2_int;
    Vector3Int => write_vector3_int, read_vector3_int;
    Color32 => write_color32, read_color32;
    Matrix4x4 => write_matrix4x4, read_matrix4x4;
    Rect => write_rect, read_rect;
    Plane => write_plane, read_plane;
    Ray => write_ray, read_ray;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub position: Vector2,
    pub size: Vector2,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    pub normal: Vector3,
    pub distance: f32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vector3,
    pub direction: Vector3,
}

impl WireWrite for Option<NetworkBehaviourRef> {
    fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
        w.write_network_behaviour(*self);
        Ok(())
    }
}
impl<'a> WireRead<'a> for Option<NetworkBehaviourRef> {
    fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
        r.read_network_behaviour()
    }
}

macro_rules! borrowed {
    ($ty:ty,$write:ident,$read:ident) => {
        impl<'a> WireWrite for Option<$ty> {
            fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
                w.$write(*self)
            }
        }
        impl<'a> WireRead<'a> for Option<$ty> {
            fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
                r.$read()
            }
        }
    };
}
borrowed!(&'a str, write_string, read_string);
borrowed!(
    &'a [u8],
    write_array_segment_and_size,
    read_array_segment_and_size
);
borrowed!(Texture2D<'a>, write_texture_2d, read_texture_2d);
borrowed!(Sprite<'a>, write_sprite, read_sprite);

#[cfg(test)]
mod tests;
