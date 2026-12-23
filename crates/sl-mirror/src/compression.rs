//! Compression.cs and DeltaCompression.cs.
use crate::{
    Error, NetworkReader, NetworkWriter, Quaternion, Result, Vector3, Vector3Long, Vector4,
};

pub fn var_uint_size(value: u64) -> usize {
    match value {
        0..=240 => 1,
        241..=2287 => 2,
        2288..=67823 => 3,
        _ => 1 + (64 - value.leading_zeros() as usize).div_ceil(8),
    }
}
fn zigzag(value: i64) -> u64 {
    ((value >> 63) ^ (value << 1)) as u64
}
pub fn var_int_size(value: i64) -> usize {
    var_uint_size(zigzag(value))
}

pub fn compress_var_uint(w: &mut NetworkWriter, value: u64) {
    match value {
        0..=240 => w.write_u8(value as u8),
        241..=2287 => {
            let offset = value - 240;
            w.write_u8(241 + (offset >> 8) as u8);
            w.write_u8(offset as u8);
        }
        2288..=67823 => {
            w.write_u8(249);
            w.write_bytes(&((value - 2288) as u16).to_be_bytes());
        }
        _ => {
            let n = var_uint_size(value) - 1;
            w.write_u8(247 + n as u8);
            w.write_bytes(&value.to_le_bytes()[..n])
        }
    }
}
pub fn decompress_var_uint(r: &mut NetworkReader<'_>) -> Result<u64> {
    let tag = r.read_u8()?;
    Ok(match tag {
        0..=240 => tag as u64,
        241..=248 => 240 + ((tag as u64 - 241) << 8) + r.read_u8()? as u64,
        249 => 2288 + r.read_u16()?.swap_bytes() as u64,
        _ => {
            let n = (tag - 247) as usize;
            let mut bytes = [0; 8];
            bytes[..n].copy_from_slice(r.read_bytes(n)?);
            u64::from_le_bytes(bytes)
        }
    })
}
pub fn compress_var_int(w: &mut NetworkWriter, value: i64) {
    compress_var_uint(w, zigzag(value))
}
pub fn decompress_var_int(r: &mut NetworkReader<'_>) -> Result<i64> {
    let n = decompress_var_uint(r)?;
    Ok((n >> 1) as i64 ^ -((n & 1) as i64))
}

pub fn compress_delta(w: &mut NetworkWriter, last: i64, current: i64) {
    compress_var_int(w, current.wrapping_sub(last))
}
pub fn decompress_delta(r: &mut NetworkReader<'_>, last: i64) -> Result<i64> {
    Ok(last.wrapping_add(decompress_var_int(r)?))
}
pub fn compress_delta_vector(w: &mut NetworkWriter, last: Vector3Long, current: Vector3Long) {
    for (a, b) in last.into_iter().zip(current) {
        compress_delta(w, a, b)
    }
}
pub fn decompress_delta_vector(
    r: &mut NetworkReader<'_>,
    mut last: Vector3Long,
) -> Result<Vector3Long> {
    for x in &mut last {
        *x = decompress_delta(r, *x)?
    }
    Ok(last)
}

/// Returns (quantized value, success). Convert.ToInt64 rounds ties to even.
/// Mirror saturates according to the original input's sign on overflow.
pub fn scale_to_long(value: f32, precision: f32) -> Result<(i64, bool)> {
    if precision == 0.0 {
        return Err(Error::Invalid("zero precision"));
    }
    let q = (value / precision).round_ties_even();
    const LIMIT: f32 = 9223372036854775808.0;
    if (-LIMIT..LIMIT).contains(&q) {
        Ok((q as i64, true))
    } else {
        Ok((if value > 0.0 { i64::MAX } else { i64::MIN }, false))
    }
}
pub fn scale_vector_to_long(value: Vector3, precision: f32) -> Result<(Vector3Long, bool)> {
    let mut out = [0; 3];
    let mut success = true;
    for (x, v) in out.iter_mut().zip(value) {
        let (q, ok) = scale_to_long(v, precision)?;
        *x = q;
        success &= ok;
    }
    Ok((out, success))
}
pub fn scale_to_float(value: i64, precision: f32) -> Result<f32> {
    if precision == 0.0 {
        return Err(Error::Invalid("zero precision"));
    }
    Ok(value as f32 * precision)
}
pub fn scale_vector_to_float(value: Vector3Long, precision: f32) -> Result<Vector3> {
    let [x, y, z] = value;
    Ok([
        scale_to_float(x, precision)?,
        scale_to_float(y, precision)?,
        scale_to_float(z, precision)?,
    ])
}
pub fn scale_float_to_ushort(value: f32, min: f32, max: f32, low: u16, high: u16) -> u16 {
    let scaled = (value - min) / (max - min) * (high as i32 - low as i32) as f32;
    low.wrapping_add(scaled as i64 as u16)
}
pub fn scale_ushort_to_float(value: u16, min: u16, max: u16, low: f32, high: f32) -> f32 {
    low + value.wrapping_sub(min) as f32 / max.wrapping_sub(min) as f32 * (high - low)
}

pub fn largest_absolute_component_index(v: Vector4) -> (usize, f32, Vector3) {
    let mut index = 0;
    for i in 1..4 {
        if v[i].abs() > v[index].abs() {
            index = i
        }
    }
    let mut rest = [0.0; 3];
    rest[..index].copy_from_slice(&v[..index]);
    rest[index..].copy_from_slice(&v[index + 1..]);
    (index, v[index].abs(), rest)
}

// Literal from Mirror, deliberately rounded to six decimal places.
#[allow(clippy::approx_constant)]
const RANGE: f32 = 0.707107;
pub fn compress_quaternion(q: Quaternion) -> u32 {
    let (index, _, rest) = largest_absolute_component_index(q);
    let [x, y, z] = rest.map(|v| {
        scale_float_to_ushort(if q[index] < 0.0 { -v } else { v }, -RANGE, RANGE, 0, 1023) as u32
    });
    ((index as u32) << 30) | (x << 20) | (y << 10) | z
}
pub fn decompress_quaternion(data: u32) -> Quaternion {
    let index = (data >> 30) as usize;
    let rest = [20, 10, 0].map(|shift| {
        scale_ushort_to_float(((data >> shift) & 1023) as u16, 0, 1023, -RANGE, RANGE)
    });
    let [x, y, z] = rest;
    let mut q = [0.0; 4];
    q[..index].copy_from_slice(&rest[..index]);
    q[index] = (1.0 - x * x - y * y - z * z).sqrt();
    q[index + 1..].copy_from_slice(&rest[index..]);
    let [a, b, c, d] = q;
    let dot = a * a + b * b + c * c + d * d;
    if dot > f32::MIN_POSITIVE {
        let norm = dot.sqrt();
        q.map(|v| v / norm)
    } else {
        [0., 0., 0., 1.]
    }
}
