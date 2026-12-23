//! The TCP console protocol between LocalAdmin and the server (`ServerOutput.TcpConsole`).
//!
//! Server to LocalAdmin: a stream of entries. A byte below 16 is a `ConsoleColor` followed by an
//! `i32` little-endian length and that many bytes of UTF-8 text. Any other byte is an
//! `OutputCodes` value on its own.
//!
//! LocalAdmin to server: an `i32` little-endian length followed by a UTF-8 command.
use std::io::{self, Read, Write};

/// `OutputCodes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    RoundRestart,
    IdleEnter,
    IdleExit,
    ExitActionReset,
    ExitActionShutdown,
    ExitActionSilentShutdown,
    ExitActionRestart,
    Heartbeat,
    Unknown(u8),
}

impl Code {
    fn from_byte(byte: u8) -> Self {
        match byte {
            16 => Self::RoundRestart,
            17 => Self::IdleEnter,
            18 => Self::IdleExit,
            19 => Self::ExitActionReset,
            20 => Self::ExitActionShutdown,
            21 => Self::ExitActionSilentShutdown,
            22 => Self::ExitActionRestart,
            23 => Self::Heartbeat,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    /// Text in a `ConsoleColor` (0 to 15).
    Text { color: u8, text: String },
    Code(Code),
}

/// Longest text entry accepted from the server.
const MAX_TEXT: usize = 1 << 24;

/// Reads the next entry. `Ok(None)` means the server closed the connection.
pub fn read_entry(reader: &mut impl Read) -> io::Result<Option<Entry>> {
    let mut first = [0; 1];
    if reader.read(&mut first)? == 0 {
        return Ok(None);
    }
    let byte = first[0];
    if byte >= 16 {
        return Ok(Some(Entry::Code(Code::from_byte(byte))));
    }
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = usize::try_from(i32::from_le_bytes(length))
        .ok()
        .filter(|&n| n <= MAX_TEXT)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid text length"))?;
    let mut text = vec![0; length];
    reader.read_exact(&mut text)?;
    Ok(Some(Entry::Text { color: byte, text: String::from_utf8_lossy(&text).into_owned() }))
}

/// Sends a command to the server.
pub fn write_command(writer: &mut impl Write, command: &str) -> io::Result<()> {
    let mut bytes = Vec::with_capacity(4 + command.len());
    bytes.extend((command.len() as i32).to_le_bytes());
    bytes.extend(command.as_bytes());
    writer.write_all(&bytes)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_and_codes() {
        let mut data = vec![14];
        data.extend(5i32.to_le_bytes());
        data.extend(b"hello");
        data.extend([23, 20]);
        let mut reader = &data[..];
        assert_eq!(read_entry(&mut reader).unwrap(), Some(Entry::Text { color: 14, text: "hello".into() }));
        assert_eq!(read_entry(&mut reader).unwrap(), Some(Entry::Code(Code::Heartbeat)));
        assert_eq!(read_entry(&mut reader).unwrap(), Some(Entry::Code(Code::ExitActionShutdown)));
        assert_eq!(read_entry(&mut reader).unwrap(), None);
    }

    #[test]
    fn rejects_negative_lengths() {
        let mut data = vec![7];
        data.extend((-1i32).to_le_bytes());
        assert!(read_entry(&mut &data[..]).is_err());
    }

    #[test]
    fn writes_length_prefixed_commands() {
        let mut out = Vec::new();
        write_command(&mut out, "players").unwrap();
        assert_eq!(&out[..4], &7i32.to_le_bytes());
        assert_eq!(&out[4..], b"players");
    }
}
