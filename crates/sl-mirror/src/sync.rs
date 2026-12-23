//! NetworkIdentity.cs, NetworkBehaviour.cs, SyncList.cs, SyncSet.cs,
//! SyncSortedSet.cs and SyncIDictionary.cs.
//!
//! Identity masks are VarUInts. Inside a component the default OnSerialize
//! writes SyncObjects first, then generated SyncVar blocks in base-to-derived
//! order. Each delta block has its own fixed-width u64, including an empty
//! SyncObject block. A class with no generated SyncVars contributes no block.
//! Initial blocks have no mask. Custom OnSerialize bodies may differ.
use crate::compression::{compress_var_uint, decompress_var_uint};
use crate::{Error, NetworkReader, NetworkWriter, Result, WireRead, WireWrite, ALLOCATION_LIMIT};

#[derive(Debug, Clone, Copy, Default)]
pub struct Component {
    pub dirty: bool,
    pub client_to_server: bool,
    pub owner_only: bool,
}

// This version of NetworkIdentity casts (1 << i) to uint before widening.
// Even though it allows 64 behaviours, indices 32..63 alias 0..31.
fn bit(index: usize) -> u64 {
    u32::wrapping_shl(1, index as u32) as u64
}

pub fn server_dirty_masks(initial: bool, components: &[Component]) -> Result<(u64, u64)> {
    if components.len() > 64 {
        return Err(Error::LengthLimit);
    }
    let (mut owner, mut observers) = (0, 0);
    for (i, c) in components.iter().enumerate() {
        if initial || (!c.client_to_server && c.dirty) {
            owner |= bit(i)
        }
        if !c.owner_only && (initial || c.dirty) {
            observers |= bit(i)
        }
    }
    Ok((owner, observers))
}

/// Emit the low eight bits of the body size before the body. This byte
/// cannot be used as a length to skip an unknown component.
pub fn write_component(
    w: &mut NetworkWriter,
    body: impl FnOnce(&mut NetworkWriter) -> Result<()>,
) -> Result<()> {
    let start = w.position();
    w.write_u8(0);
    if let Err(e) = body(w) {
        w.buffer.truncate(start);
        return Err(e);
    }
    let len = w
        .position()
        .checked_sub(start + 1)
        .ok_or(Error::Invalid("component writer reset"))?;
    w.buffer[start] = len as u8;
    Ok(())
}

pub fn read_component<'a, T>(
    r: &mut NetworkReader<'a>,
    body: impl FnOnce(&mut NetworkReader<'a>) -> Result<T>,
) -> Result<T> {
    let safety = r.read_u8()?;
    let mut input = NetworkReader::new(r.tail());
    let result = body(&mut input);
    let consumed = input.position();
    // Mirror.ErrorCorrection replaces only the low byte. Never seek beyond EOF.
    let corrected = (consumed & !255) | safety as usize;
    r.read_bytes(corrected)?;
    let value = result?;
    if consumed as u8 != safety {
        return Err(Error::ComponentSize { safety, consumed });
    }
    Ok(value)
}

/// The callback writes a component's OnSerialize body once for both recipients.
/// Zero masks produce no bytes, even for initial state.
pub fn serialize_server(
    initial: bool,
    components: &[Component],
    owner: &mut NetworkWriter,
    observers: &mut NetworkWriter,
    mut body: impl FnMut(usize, &mut NetworkWriter) -> Result<()>,
) -> Result<()> {
    let (a, b) = server_dirty_masks(initial, components)?;
    if a != 0 {
        compress_var_uint(owner, a)
    }
    if b != 0 {
        compress_var_uint(observers, b)
    }
    for i in 0..components.len() {
        let mask = bit(i);
        if a & mask != 0 {
            let start = owner.position();
            write_component(owner, |w| body(i, w))?;
            if b & mask != 0 {
                observers.write_bytes(&owner.as_slice()[start..])
            }
        } else if b & mask != 0 {
            write_component(observers, |w| body(i, w))?
        }
    }
    Ok(())
}

/// Decode an identity payload using the receiver's ordered component schema.
pub fn read_identity<'a>(
    r: &mut NetworkReader<'a>,
    component_count: usize,
    mut body: impl FnMut(usize, &mut NetworkReader<'a>) -> Result<()>,
) -> Result<u64> {
    if component_count > 64 {
        return Err(Error::LengthLimit);
    }
    if r.remaining() == 0 {
        return Ok(0);
    }
    let mask = decompress_var_uint(r)?;
    if mask >> component_count.min(32) != 0 {
        return Err(Error::Invalid("unknown component bit"));
    }
    for i in 0..component_count {
        if mask & bit(i) != 0 {
            read_component(r, |r| body(i, r))?
        }
    }
    Ok(mask)
}

/// `NetworkIdentity.DeserializeServer`: decode a client `EntityStateMessage` payload.
/// Only `ClientToServer` components are read; other set bits are skipped without consuming
/// bytes. The mask is read unconditionally (EOF is an error, like the C# throw).
pub fn deserialize_server<'a>(
    r: &mut NetworkReader<'a>,
    components: &[Component],
    mut body: impl FnMut(usize, &mut NetworkReader<'a>) -> Result<()>,
) -> Result<u64> {
    if components.len() > 64 {
        return Err(Error::LengthLimit);
    }
    let mask = decompress_var_uint(r)?;
    for (i, c) in components.iter().enumerate() {
        if mask & bit(i) != 0 && c.client_to_server {
            read_component(r, |r| body(i, r))?
        }
    }
    Ok(mask)
}

fn visit_bits(mut mask: u64, mut visit: impl FnMut(usize) -> Result<()>) -> Result<()> {
    while mask != 0 {
        visit(mask.trailing_zeros() as usize)?;
        mask &= mask - 1;
    }
    Ok(())
}

/// A field mask selects the bits declared by this class. Generated overrides
/// write the entire shared dirty mask even when some bits belong to a base class.
pub fn write_sync_vars(
    w: &mut NetworkWriter,
    initial: bool,
    fields: u64,
    dirty: u64,
    mut write: impl FnMut(usize, &mut NetworkWriter) -> Result<()>,
) -> Result<()> {
    if fields == 0 {
        return Ok(());
    }
    if !initial {
        w.write_u64(dirty)
    }
    visit_bits(if initial { fields } else { fields & dirty }, |i| {
        write(i, w)
    })
}
pub fn read_sync_vars<'a>(
    r: &mut NetworkReader<'a>,
    initial: bool,
    fields: u64,
    mut read: impl FnMut(usize, &mut NetworkReader<'a>) -> Result<()>,
) -> Result<u64> {
    if fields == 0 {
        return Ok(0);
    }
    let mask = if initial { fields } else { r.read_u64()? };
    visit_bits(fields & mask, |i| read(i, r))?;
    Ok(mask)
}

fn object_mask(count: usize) -> Result<u64> {
    match count {
        0..=63 => Ok((1u64 << count) - 1),
        64 => Ok(u64::MAX),
        _ => Err(Error::LengthLimit),
    }
}
pub fn write_sync_objects(
    w: &mut NetworkWriter,
    initial: bool,
    count: usize,
    dirty: u64,
    mut write: impl FnMut(usize, &mut NetworkWriter) -> Result<()>,
) -> Result<()> {
    let fields = object_mask(count)?;
    if !initial {
        w.write_u64(dirty)
    }
    visit_bits(if initial { fields } else { fields & dirty }, |i| {
        write(i, w)
    })
}
pub fn read_sync_objects<'a>(
    r: &mut NetworkReader<'a>,
    initial: bool,
    count: usize,
    mut read: impl FnMut(usize, &mut NetworkReader<'a>) -> Result<()>,
) -> Result<u64> {
    let fields = object_mask(count)?;
    let mask = if initial { fields } else { r.read_u64()? };
    visit_bits(fields & mask, |i| read(i, r))?;
    Ok(mask)
}

// Dictionary snapshots interleave each key and its value.
impl<K: WireWrite, V: WireWrite> WireWrite for (K, V) {
    fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
        self.0.write_to(w)?;
        self.1.write_to(w)
    }
}
impl<'a, K: WireRead<'a>, V: WireRead<'a>> WireRead<'a> for (K, V) {
    fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
        Ok((r.read()?, r.read()?))
    }
}

/// For SyncSortedSet pass items in comparer order. For dictionaries pass (K,V).
pub fn write_snapshot<T: WireWrite>(
    w: &mut NetworkWriter,
    items: &[T],
    changes_ahead: u32,
) -> Result<()> {
    write_counted(w, items)?;
    w.write_u32(changes_ahead);
    Ok(())
}
pub fn read_snapshot<'a, T: WireRead<'a>>(r: &mut NetworkReader<'a>) -> Result<(Vec<T>, u32)> {
    let count = r.read_u32()?;
    let items = read_counted(r, count, 0)?;
    Ok((items, r.read_u32()?))
}
fn write_counted<T: WireWrite>(w: &mut NetworkWriter, items: &[T]) -> Result<()> {
    if items.len() > ALLOCATION_LIMIT {
        return Err(Error::LengthLimit);
    }
    w.write_u32(items.len() as u32);
    for item in items {
        item.write_to(w)?
    }
    Ok(())
}
fn read_counted<'a, T: WireRead<'a>>(
    r: &mut NetworkReader<'a>,
    count: u32,
    skip: u32,
) -> Result<Vec<T>> {
    if count as usize > ALLOCATION_LIMIT {
        return Err(Error::LengthLimit);
    }
    let mut values = Vec::new();
    for i in 0..count {
        let item = r.read()?;
        if i >= skip {
            values.push(item)
        }
    }
    Ok(values)
}
pub fn write_delta<Op: WireWrite>(w: &mut NetworkWriter, ops: &[Op]) -> Result<()> {
    write_counted(w, ops)
}
/// Consume changes already included in the snapshot, returning only new operations.
pub fn read_delta<'a, Op: WireRead<'a>>(
    r: &mut NetworkReader<'a>,
    changes_ahead: &mut u32,
) -> Result<Vec<Op>> {
    let count = r.read_u32()?;
    let changes = read_counted(r, count, *changes_ahead)?;
    *changes_ahead = changes_ahead.saturating_sub(count);
    Ok(changes)
}

macro_rules! operations {
    ($name:ident<$($t:ident),+> { $($tag:literal => $op:ident $(($($field:ident:$ty:ty),+))?),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name<$($t),+> { $($op $(($($ty),+))?),+ }
        impl<$($t: WireWrite),+> WireWrite for $name<$($t),+> {
            fn write_to(&self, w: &mut NetworkWriter) -> Result<()> {
                match self {
                    $(Self::$op $(($($field),+))? => {
                        w.write_u8($tag);
                        $($($field.write_to(w)?;)+)?
                    }),+
                }
                Ok(())
            }
        }
        impl<'a, $($t: WireRead<'a>),+> WireRead<'a> for $name<$($t),+> {
            fn read_from(r: &mut NetworkReader<'a>) -> Result<Self> {
                Ok(match r.read_u8()? {
                    $($tag => Self::$op $(($(r.read::<$ty>()?),+))?,)+
                    _ => return Err(Error::Invalid(concat!("unknown ", stringify!($name)))),
                })
            }
        }
    }
}
operations!(ListOp<T> {
    0 => Add(item: T),
    1 => Clear,
    2 => Insert(index: u32, item: T),
    3 => RemoveAt(index: u32),
    4 => Set(index: u32, item: T),
});
operations!(SetOp<T> {
    0 => Add(item: T),
    1 => Clear,
    2 => Remove(item: T),
});
pub type SortedSetOp<T> = SetOp<T>;
operations!(DictionaryOp<K, V> {
    0 => Add(key: K, value: V),
    1 => Clear,
    2 => Remove(key: K),
    3 => Set(key: K, value: V),
});
