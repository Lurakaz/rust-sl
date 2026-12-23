//! NetworkWriter.cs and NetworkWriterExtensions.cs.
use crate::*;

#[derive(Debug, Default, Clone)]
pub struct NetworkWriter {
    pub(crate) buffer: Vec<u8>,
}

macro_rules! numbers {
    ($($method:ident: $ty:ty),*) => {$(
        pub fn $method(&mut self, value: $ty) {
            self.write_bytes(&value.to_le_bytes())
        }
    )*}
}
macro_rules! vectors {
    ($($method:ident: $ty:ty => $elem:ident),*) => {$(
        pub fn $method(&mut self, value: $ty) {
            for x in value { self.$elem(x) }
        }
    )*}
}

impl NetworkWriter {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
        }
    }
    pub fn position(&self) -> usize {
        self.buffer.len()
    }
    pub fn reset(&mut self) {
        self.buffer.clear()
    }
    /// Rewind to `len` bytes (`Position = len`).
    pub fn truncate(&mut self, len: usize) {
        self.buffer.truncate(len)
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.buffer
    }
    pub fn into_vec(self) -> Vec<u8> {
        self.buffer
    }
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes)
    }
    pub fn write<T: WireWrite>(&mut self, value: T) -> Result<()> {
        value.write_to(self)
    }

    /// The one-byte HasValue flag precedes the value for all nullable value types.
    pub fn write_nullable<T: WireWrite>(&mut self, value: Option<T>) -> Result<()> {
        self.write_bool(value.is_some());
        if let Some(v) = value {
            v.write_to(self)?
        }
        Ok(())
    }

    numbers!(
        write_u8: u8,
        write_i8: i8,
        write_u16: u16,
        write_i16: i16,
        write_u32: u32,
        write_i32: i32,
        write_u64: u64,
        write_i64: i64,
        write_f32: f32,
        write_f64: f64
    );

    /// A .NET char is a UTF-16 code unit, including unpaired surrogates.
    pub fn write_char(&mut self, unit: u16) {
        self.write_u16(unit)
    }
    pub fn write_bool(&mut self, value: bool) {
        self.write_u8(value.into())
    }
    pub fn write_decimal(&mut self, v: Decimal) {
        for part in [v.flags, v.hi, v.lo, v.mid] {
            self.write_u32(part)
        }
    }
    pub fn write_guid(&mut self, value: Guid) {
        self.write_bytes(&swap_guid_fields(value))
    }
    pub fn write_date_time(&mut self, value: DateTime) {
        self.write_f64(value.oa_date())
    }

    pub fn write_string(&mut self, value: Option<&str>) -> Result<()> {
        if let Some(s) = value {
            if s.len() > MAX_STRING_LENGTH {
                return Err(Error::LengthLimit);
            }
            self.write_u16(s.len() as u16 + 1);
            self.write_bytes(s.as_bytes());
        } else {
            self.write_u16(0)
        }
        Ok(())
    }
    pub fn write_uri(&mut self, value: Option<&str>) -> Result<()> {
        self.write_string(value)
    }
    pub fn write_bytes_and_size(&mut self, value: Option<&[u8]>) -> Result<()> {
        if let Some(bytes) = value {
            if bytes.len() > i32::MAX as usize {
                return Err(Error::LengthLimit);
            }
            self.write_u32(bytes.len() as u32 + 1);
            self.write_bytes(bytes);
        } else {
            self.write_u32(0)
        }
        Ok(())
    }
    pub fn write_array_segment_and_size(&mut self, value: Option<&[u8]>) -> Result<()> {
        self.write_bytes_and_size(value)
    }

    pub fn write_list<T: WireWrite>(&mut self, items: Option<&[T]>) -> Result<()> {
        if let Some(items) = items {
            if items.len() > ALLOCATION_LIMIT {
                return Err(Error::LengthLimit);
            }
            self.write_array_segment(items)?;
        } else {
            self.write_i32(-1)
        }
        Ok(())
    }
    pub fn write_array<T: WireWrite>(&mut self, items: Option<&[T]>) -> Result<()> {
        self.write_list(items)
    }
    /// Generic ArraySegment<T> uses an unadjusted signed count.
    pub fn write_array_segment<T: WireWrite>(&mut self, items: &[T]) -> Result<()> {
        self.write_i32(items.len().try_into().map_err(|_| Error::LengthLimit)?);
        for item in items {
            item.write_to(self)?
        }
        Ok(())
    }

    vectors!(
        write_vector2: Vector2 => write_f32,
        write_vector3: Vector3 => write_f32,
        write_vector4: Vector4 => write_f32,
        write_vector2_int: Vector2Int => write_i32,
        write_vector3_int: Vector3Int => write_i32,
        write_color: Color => write_f32,
        write_color32: Color32 => write_u8,
        write_quaternion: Quaternion => write_f32,
        write_matrix4x4: Matrix4x4 => write_vector4
    );

    pub fn write_rect(&mut self, v: Rect) {
        self.write_vector2(v.position);
        self.write_vector2(v.size)
    }
    pub fn write_plane(&mut self, v: Plane) {
        self.write_vector3(v.normal);
        self.write_f32(v.distance)
    }
    pub fn write_ray(&mut self, v: Ray) {
        self.write_vector3(v.origin);
        self.write_vector3(v.direction)
    }
    /// Transform and GameObject references also use this encoding.
    pub fn write_network_identity(&mut self, id: Option<u32>) {
        self.write_u32(id.unwrap_or(0))
    }
    pub fn write_network_behaviour(&mut self, value: Option<NetworkBehaviourRef>) {
        self.write_network_identity(value.map(|v| v.net_id));
        if let Some(v) = value.filter(|v| v.net_id != 0) {
            self.write_u8(v.component_index)
        }
    }
    pub fn write_texture_2d(&mut self, texture: Option<Texture2D<'_>>) -> Result<()> {
        if let Some(t) = texture {
            let count = pixel_count(t.width, t.height)?;
            if count * 4 != t.pixels.len() {
                return Err(Error::Invalid("pixel count mismatch"));
            }
            self.write_i16(t.width);
            self.write_i16(t.height);
            self.write_i32(count as i32);
            self.write_bytes(t.pixels);
        } else {
            self.write_i16(-1)
        }
        Ok(())
    }
    pub fn write_sprite(&mut self, sprite: Option<Sprite<'_>>) -> Result<()> {
        self.write_texture_2d(sprite.map(|v| v.texture))?;
        if let Some(s) = sprite {
            self.write_rect(s.rect);
            self.write_vector2(s.pivot)
        }
        Ok(())
    }
}
