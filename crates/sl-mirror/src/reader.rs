//! NetworkReader.cs and NetworkReaderExtensions.cs.
use crate::*;

#[derive(Debug, Clone, Copy)]
pub struct NetworkReader<'a> {
    input: &'a [u8],
    position: usize,
}

macro_rules! numbers {
    ($($method:ident: $ty:ty),*) => {$(
        pub fn $method(&mut self) -> Result<$ty> {
            let mut bytes = [0; std::mem::size_of::<$ty>()];
            bytes.copy_from_slice(self.read_bytes(std::mem::size_of::<$ty>())?);
            Ok(<$ty>::from_le_bytes(bytes))
        }
    )*}
}
macro_rules! vectors {
    ($($method:ident: $ty:ty),*) => {$(
        pub fn $method(&mut self) -> Result<$ty> {
            let mut v = <$ty>::default();
            for x in &mut v { *x = self.read()? }
            Ok(v)
        }
    )*}
}

impl<'a> NetworkReader<'a> {
    pub fn new(input: &'a [u8]) -> Self {
        Self { input, position: 0 }
    }
    pub fn position(&self) -> usize {
        self.position
    }
    pub fn remaining(&self) -> usize {
        self.input.len() - self.position
    }
    pub fn tail(&self) -> &'a [u8] {
        &self.input[self.position..]
    }
    pub fn read_bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        let bytes = self.tail().get(..count).ok_or(Error::Eof {
            needed: count,
            remaining: self.remaining(),
        })?;
        self.position += count;
        Ok(bytes)
    }
    pub fn read<T: WireRead<'a>>(&mut self) -> Result<T> {
        T::read_from(self)
    }
    pub fn read_nullable<T: WireRead<'a>>(&mut self) -> Result<Option<T>> {
        if self.read_bool()? {
            self.read().map(Some)
        } else {
            Ok(None)
        }
    }

    numbers!(
        read_u8: u8,
        read_i8: i8,
        read_u16: u16,
        read_i16: i16,
        read_u32: u32,
        read_i32: i32,
        read_u64: u64,
        read_i64: i64,
        read_f32: f32,
        read_f64: f64
    );

    pub fn read_char(&mut self) -> Result<u16> {
        self.read_u16()
    }
    pub fn read_bool(&mut self) -> Result<bool> {
        Ok(self.read_u8()? != 0)
    }
    pub fn read_decimal(&mut self) -> Result<Decimal> {
        Ok(Decimal {
            flags: self.read_u32()?,
            hi: self.read_u32()?,
            lo: self.read_u32()?,
            mid: self.read_u32()?,
        })
    }
    pub fn read_guid(&mut self) -> Result<Guid> {
        let mut guid = [0; 16];
        guid.copy_from_slice(self.read_bytes(16)?);
        Ok(swap_guid_fields(guid))
    }
    pub fn read_date_time(&mut self) -> Result<DateTime> {
        DateTime::from_oa_date(self.read_f64()?)
    }

    pub fn read_string(&mut self) -> Result<Option<&'a str>> {
        let Some(n) = self.read_u16()?.checked_sub(1) else {
            return Ok(None);
        };
        std::str::from_utf8(self.read_bytes(n as usize)?)
            .map(Some)
            .map_err(|_| Error::InvalidUtf8)
    }
    pub fn read_uri(&mut self) -> Result<Option<&'a str>> {
        Ok(self.read_string()?.filter(|s| !s.trim().is_empty()))
    }
    fn sized_bytes(&mut self, limit: usize) -> Result<Option<&'a [u8]>> {
        let Some(n) = self.read_u32()?.checked_sub(1) else {
            return Ok(None);
        };
        if n as usize > limit {
            return Err(Error::LengthLimit);
        }
        self.read_bytes(n as usize).map(Some)
    }
    pub fn read_bytes_and_size(&mut self) -> Result<Option<&'a [u8]>> {
        self.sized_bytes(ALLOCATION_LIMIT)
    }
    pub fn read_array_segment_and_size(&mut self) -> Result<Option<&'a [u8]>> {
        self.sized_bytes(i32::MAX as usize)
    }

    pub fn read_list<T: WireRead<'a>>(&mut self) -> Result<Option<Vec<T>>> {
        let n = self.read_i32()?;
        if n < 0 {
            return Ok(None);
        }
        if n as usize > ALLOCATION_LIMIT {
            return Err(Error::LengthLimit);
        }
        // Grow only as elements arrive, never reserve a peer-supplied count.
        let mut values = Vec::new();
        for _ in 0..n {
            values.push(self.read()?)
        }
        Ok(Some(values))
    }
    pub fn read_array<T: WireRead<'a>>(&mut self) -> Result<Option<Vec<T>>> {
        self.read_list()
    }

    vectors!(
        read_vector2: Vector2,
        read_vector3: Vector3,
        read_vector4: Vector4,
        read_vector2_int: Vector2Int,
        read_vector3_int: Vector3Int,
        read_color: Color,
        read_color32: Color32,
        read_quaternion: Quaternion,
        read_matrix4x4: Matrix4x4
    );

    pub fn read_rect(&mut self) -> Result<Rect> {
        Ok(Rect {
            position: self.read_vector2()?,
            size: self.read_vector2()?,
        })
    }
    pub fn read_plane(&mut self) -> Result<Plane> {
        Ok(Plane {
            normal: self.read_vector3()?,
            distance: self.read_f32()?,
        })
    }
    pub fn read_ray(&mut self) -> Result<Ray> {
        Ok(Ray {
            origin: self.read_vector3()?,
            direction: self.read_vector3()?,
        })
    }
    /// Transform and GameObject references also use this encoding.
    pub fn read_network_identity(&mut self) -> Result<Option<u32>> {
        let id = self.read_u32()?;
        Ok((id != 0).then_some(id))
    }
    pub fn read_network_behaviour(&mut self) -> Result<Option<NetworkBehaviourRef>> {
        let Some(net_id) = self.read_network_identity()? else {
            return Ok(None);
        };
        Ok(Some(NetworkBehaviourRef {
            net_id,
            component_index: self.read_u8()?,
        }))
    }
    pub fn read_texture_2d(&mut self) -> Result<Option<Texture2D<'a>>> {
        let width = self.read_i16()?;
        if width == -1 {
            return Ok(None);
        }
        let height = self.read_i16()?;
        let n = pixel_count(width, height)?;
        if self.read_i32()? != n as i32 {
            return Err(Error::Invalid("pixel count mismatch"));
        }
        Ok(Some(Texture2D {
            width,
            height,
            pixels: self.read_bytes(n * 4)?,
        }))
    }
    pub fn read_sprite(&mut self) -> Result<Option<Sprite<'a>>> {
        let Some(texture) = self.read_texture_2d()? else {
            return Ok(None);
        };
        Ok(Some(Sprite {
            texture,
            rect: self.read_rect()?,
            pivot: self.read_vector2()?,
        }))
    }
}
