//! LiteNetLib `NetDataWriter` / `NetDataReader` wire format (connect/reject payloads).
//!
//! Little-endian primitives; strings are `u16 (utf8_len + 1)` with 0 meaning empty;
//! byte arrays (`PutBytesWithLength`) are `u16 len` + bytes.

#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("string longer than 65534 bytes")]
pub struct StringTooLong;

#[derive(Default, Clone, Debug)]
pub struct NetDataWriter {
    buf: Vec<u8>,
}

impl NetDataWriter {
    pub fn new() -> Self {
        Self { buf: Vec::with_capacity(64) }
    }
    #[inline]
    pub fn reset(&mut self) {
        self.buf.clear();
    }
    #[inline]
    pub fn data(&self) -> &[u8] {
        &self.buf
    }
    #[inline]
    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }
    #[inline]
    pub fn put_u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }
    #[inline]
    pub fn put_bool(&mut self, v: bool) -> &mut Self {
        self.put_u8(v as u8)
    }
    #[inline]
    pub fn put_u16(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    #[inline]
    pub fn put_i32(&mut self, v: i32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    #[inline]
    pub fn put_u32(&mut self, v: u32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    #[inline]
    pub fn put_i64(&mut self, v: i64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    #[inline]
    pub fn put_f32(&mut self, v: f32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Fallible `Put(string)`: `Err` where the C# `checked((ushort)(bytes + 1))` would throw.
    pub fn try_put_str(&mut self, s: &str) -> Result<&mut Self, StringTooLong> {
        if s.len() + 1 > u16::MAX as usize {
            return Err(StringTooLong);
        }
        Ok(self.put_str(s))
    }

    /// `Put(string)`: empty/null -> u16 0, else u16(bytes+1) + utf8. Panics past 65534 bytes;
    /// use [`Self::try_put_str`] for untrusted lengths.
    pub fn put_str(&mut self, s: &str) -> &mut Self {
        if s.is_empty() {
            return self.put_u16(0);
        }
        let len = u16::try_from(s.len() + 1).expect("string too long for NetDataWriter");
        self.put_u16(len);
        self.buf.extend_from_slice(s.as_bytes());
        self
    }
    /// `PutBytesWithLength`.
    pub fn put_bytes_with_length(&mut self, b: &[u8]) -> &mut Self {
        let len = u16::try_from(b.len()).expect("byte array too long");
        self.put_u16(len);
        self.buf.extend_from_slice(b);
        self
    }
    #[inline]
    pub fn put_raw(&mut self, b: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(b);
        self
    }
}

/// Zero-copy reader. `try_*` mirror the C# `TryGet*` (no advance on failure);
/// `get_*` return `None` on EOF where C# would throw.
#[derive(Clone, Debug)]
pub struct NetDataReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NetDataReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    #[inline]
    pub fn position(&self) -> usize {
        self.pos
    }
    #[inline]
    pub fn set_position(&mut self, p: usize) {
        self.pos = p.min(self.data.len());
    }
    #[inline]
    pub fn available(&self) -> usize {
        self.data.len() - self.pos
    }
    #[inline]
    pub fn remaining(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    #[inline]
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let s = self.data.get(self.pos..self.pos + N)?;
        self.pos += N;
        Some(s.try_into().unwrap())
    }

    pub fn try_u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    /// `TryGetBool`: C# `GetBool` is `GetByte() == 1`.
    pub fn try_bool(&mut self) -> Option<bool> {
        self.try_u8().map(|b| b == 1)
    }
    pub fn try_u16(&mut self) -> Option<u16> {
        self.take::<2>().map(u16::from_le_bytes)
    }
    pub fn try_i32(&mut self) -> Option<i32> {
        self.take::<4>().map(i32::from_le_bytes)
    }
    pub fn try_u32(&mut self) -> Option<u32> {
        self.take::<4>().map(u32::from_le_bytes)
    }
    pub fn try_i64(&mut self) -> Option<i64> {
        self.take::<8>().map(i64::from_le_bytes)
    }
    pub fn peek_u16(&self) -> Option<u16> {
        self.data.get(self.pos..self.pos + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
    }

    /// `TryGetString`: requires `available >= encoded + 1` (i.e. 2-byte prefix + bytes).
    /// Strict UTF-8 like LiteNetLib's `UTF8Encoding(throwOnInvalidBytes: true)`; invalid -> `None`
    /// without advancing.
    pub fn try_string(&mut self) -> Option<String> {
        if self.available() < 2 {
            return None;
        }
        let n = self.peek_u16()? as usize;
        if self.available() < n + 1 {
            return None;
        }
        if n == 0 {
            self.pos += 2;
            return Some(String::new());
        }
        let len = n - 1;
        let s = std::str::from_utf8(&self.data[self.pos + 2..self.pos + 2 + len]).ok()?.to_owned();
        self.pos += 2 + len;
        Some(s)
    }

    /// Like [`Self::try_string`] but distinguishes "not enough bytes" (`Ok(None)`) from
    /// invalid UTF-8 (`Err`), which the C# surfaces as a `DecoderFallbackException`.
    pub fn try_string_checked(&mut self) -> Result<Option<String>, std::str::Utf8Error> {
        if self.available() < 2 {
            return Ok(None);
        }
        let n = self.peek_u16().unwrap_or(0) as usize;
        if self.available() < n + 1 {
            return Ok(None);
        }
        if n == 0 {
            self.pos += 2;
            return Ok(Some(String::new()));
        }
        let len = n - 1;
        let s = std::str::from_utf8(&self.data[self.pos + 2..self.pos + 2 + len])?.to_owned();
        self.pos += 2 + len;
        Ok(Some(s))
    }

    /// `TryGetBytesWithLength`.
    pub fn try_bytes_with_length(&mut self) -> Option<&'a [u8]> {
        let n = self.peek_u16()? as usize;
        if self.available() < 2 + n {
            return None;
        }
        self.pos += 2;
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_roundtrip() {
        let mut w = NetDataWriter::new();
        w.put_str("abc").put_str("").put_bytes_with_length(&[1, 2, 3]).put_i64(-5);
        assert_eq!(&w.data()[..5], &[4, 0, b'a', b'b', b'c']);
        let mut r = NetDataReader::new(w.data());
        assert_eq!(r.try_string().unwrap(), "abc");
        assert_eq!(r.try_string().unwrap(), "");
        assert_eq!(r.try_bytes_with_length().unwrap(), &[1, 2, 3]);
        assert_eq!(r.try_i64().unwrap(), -5);
        assert!(r.try_u8().is_none());
    }

    #[test]
    fn truncated_string_does_not_advance() {
        let mut r = NetDataReader::new(&[5, 0, b'a']);
        assert!(r.try_string().is_none());
        assert_eq!(r.position(), 0);
    }
}
