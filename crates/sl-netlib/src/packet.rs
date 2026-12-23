//! Packet header layout (`NetPacket.cs`, `PacketProperty.cs`, `DeliveryMethod.cs`).
//!
//! byte0: bits 0-4 property, bits 5-6 connection number, bit 7 fragmented.
//! Channeled: [1..3) sequence u16, [3] channel id. Fragmented adds id/part/total (u16 each).

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketProperty {
    Unreliable = 0,
    Channeled = 1,
    Ack = 2,
    Ping = 3,
    Pong = 4,
    ConnectRequest = 5,
    ConnectAccept = 6,
    Disconnect = 7,
    UnconnectedMessage = 8,
    MtuCheck = 9,
    MtuOk = 10,
    Broadcast = 11,
    Merged = 12,
    ShutdownOk = 13,
    PeerNotFound = 14,
    InvalidProtocol = 15,
    NatMessage = 16,
    Empty = 17,
    ReliableMerged = 18,
}

pub const PROPERTIES_COUNT: u8 = 19;

impl PacketProperty {
    #[inline]
    pub fn from_u8(v: u8) -> Option<Self> {
        if v < PROPERTIES_COUNT {
            // SAFETY: repr(u8), contiguous 0..19.
            Some(unsafe { std::mem::transmute::<u8, PacketProperty>(v) })
        } else {
            None
        }
    }

    /// `NetPacket.HeaderSizes`.
    #[inline]
    pub const fn header_size(self) -> usize {
        match self {
            Self::Channeled | Self::Ack | Self::ReliableMerged => 4,
            Self::Ping => 3,
            Self::ConnectRequest => 18,
            Self::ConnectAccept => 15,
            Self::Disconnect => 9,
            Self::Pong => 11,
            _ => 1,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeliveryMethod {
    ReliableUnordered = 0,
    Sequenced = 1,
    ReliableOrdered = 2,
    ReliableSequenced = 3,
    Unreliable = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisconnectReason {
    ConnectionFailed,
    Timeout,
    HostUnreachable,
    NetworkUnreachable,
    RemoteConnectionClose,
    DisconnectPeerCalled,
    ConnectionRejected,
    InvalidProtocol,
    UnknownHost,
    Reconnect,
    PeerToPeerConnection,
    PeerNotFound,
}

// ---- raw accessors over a packet buffer ----

#[inline]
pub fn property(p: &[u8]) -> u8 {
    p[0] & 0x1F
}
#[inline]
pub fn set_property(p: &mut [u8], prop: PacketProperty) {
    p[0] = (p[0] & 0xE0) | prop as u8;
}
#[inline]
pub fn connection_number(p: &[u8]) -> u8 {
    (p[0] & 0x60) >> 5
}
#[inline]
pub fn set_connection_number(p: &mut [u8], n: u8) {
    p[0] = (p[0] & 0x9F) | (n << 5);
}
#[inline]
pub fn is_fragmented(p: &[u8]) -> bool {
    p[0] & 0x80 != 0
}
#[inline]
pub fn mark_fragmented(p: &mut [u8]) {
    p[0] |= 0x80;
}
#[inline]
pub fn sequence(p: &[u8]) -> u16 {
    u16::from_le_bytes([p[1], p[2]])
}
#[inline]
pub fn set_sequence(p: &mut [u8], s: u16) {
    p[1..3].copy_from_slice(&s.to_le_bytes());
}
#[inline]
pub fn channel_id(p: &[u8]) -> u8 {
    p[3]
}
#[inline]
pub fn set_channel_id(p: &mut [u8], c: u8) {
    p[3] = c;
}
#[inline]
pub fn fragment_id(p: &[u8]) -> u16 {
    u16::from_le_bytes([p[4], p[5]])
}
#[inline]
pub fn fragment_part(p: &[u8]) -> u16 {
    u16::from_le_bytes([p[6], p[7]])
}
#[inline]
pub fn fragments_total(p: &[u8]) -> u16 {
    u16::from_le_bytes([p[8], p[9]])
}
#[inline]
pub fn set_fragment_header(p: &mut [u8], id: u16, part: u16, total: u16) {
    p[4..6].copy_from_slice(&id.to_le_bytes());
    p[6..8].copy_from_slice(&part.to_le_bytes());
    p[8..10].copy_from_slice(&total.to_le_bytes());
}

/// New zeroed packet with `prop` set and `payload` bytes after the header.
#[inline]
pub fn new_packet(prop: PacketProperty, payload: usize) -> Vec<u8> {
    let mut v = vec![0u8; prop.header_size() + payload];
    v[0] = prop as u8;
    v
}

/// `NetPacket.Verify`.
pub fn verify(p: &[u8]) -> bool {
    if p.is_empty() {
        return false;
    }
    let Some(prop) = PacketProperty::from_u8(property(p)) else { return false };
    let hs = prop.header_size();
    if p.len() < hs {
        return false;
    }
    if is_fragmented(p) {
        return p.len() >= hs + 6;
    }
    true
}

#[inline]
pub fn read_i64(p: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(p[at..at + 8].try_into().unwrap())
}
#[inline]
pub fn read_i32(p: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(p[at..at + 4].try_into().unwrap())
}

/// Parsed `NetConnectRequestPacket` (header 18 + address bytes + user data).
#[derive(Clone, Debug)]
pub struct ConnectRequestPacket {
    pub connection_time: i64,
    pub connection_number: u8,
    pub peer_id: i32,
    pub target_address: Vec<u8>,
    pub data: Vec<u8>,
}

impl ConnectRequestPacket {
    pub fn protocol_id(p: &[u8]) -> i32 {
        read_i32(p, 1)
    }

    pub fn parse(p: &[u8]) -> Option<Self> {
        let connection_number = connection_number(p);
        if connection_number >= crate::consts::MAX_CONNECTION_NUMBER {
            return None;
        }
        let connection_time = read_i64(p, 5);
        let peer_id = read_i32(p, 13);
        let alen = p[17] as usize;
        if alen != 16 && alen != 28 {
            return None;
        }
        if p.len() < 18 + alen {
            return None;
        }
        Some(Self {
            connection_time,
            connection_number,
            peer_id,
            target_address: p[18..18 + alen].to_vec(),
            data: p[18 + alen..].to_vec(),
        })
    }
}

/// `NetConnectAcceptPacket.Make`.
pub fn make_connect_accept(connect_time: i64, connect_num: u8, local_peer_id: i32) -> Vec<u8> {
    let mut p = new_packet(PacketProperty::ConnectAccept, 0);
    p[1..9].copy_from_slice(&connect_time.to_le_bytes());
    p[9] = connect_num;
    p[11..15].copy_from_slice(&local_peer_id.to_le_bytes());
    p
}

/// `NetConnectAcceptPacket.MakeNetworkChanged` (PeerNotFound property, 15 bytes).
pub fn make_network_changed(connect_time: i64, connect_num: u8, remote_id: i32) -> Vec<u8> {
    let mut p = new_packet(PacketProperty::PeerNotFound, 14);
    p[1..9].copy_from_slice(&connect_time.to_le_bytes());
    p[9] = connect_num;
    p[10] = 1;
    p[11..15].copy_from_slice(&remote_id.to_le_bytes());
    p
}

/// Disconnect packet: [hdr][connect_time i64][data].
pub fn make_disconnect(connect_num: u8, connect_time: i64, data: &[u8]) -> Vec<u8> {
    let mut p = new_packet(PacketProperty::Disconnect, data.len());
    set_connection_number(&mut p, connect_num);
    p[1..9].copy_from_slice(&connect_time.to_le_bytes());
    p[9..].copy_from_slice(data);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_bits() {
        let mut p = new_packet(PacketProperty::Channeled, 0);
        set_connection_number(&mut p, 3);
        mark_fragmented(&mut p);
        assert_eq!(property(&p), 1);
        assert_eq!(connection_number(&p), 3);
        assert!(is_fragmented(&p));
        set_property(&mut p, PacketProperty::Ack);
        assert_eq!(property(&p), 2);
        assert_eq!(connection_number(&p), 3);
    }

    #[test]
    fn verify_rules() {
        assert!(!verify(&[0xFF, 0xFF, 0xFF, 0xFF, b'T']));
        assert!(!verify(&[PacketProperty::Channeled as u8, 0, 0]));
        assert!(verify(&[PacketProperty::Channeled as u8, 0, 0, 0]));
        assert!(!verify(&[0x80 | PacketProperty::Channeled as u8, 0, 0, 0, 0]));
    }
}
