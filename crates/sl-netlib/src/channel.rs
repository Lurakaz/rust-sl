//! Reliable (ordered/unordered) and sequenced (reliable/unreliable) channels.
//! Ports `ReliableChannel.cs` and `SequencedChannel.cs` bit-for-bit.
//!
//! Channels never touch the socket: outgoing packets are pushed into `ChannelIo::send`
//! (later fed through the peer's merge buffer), incoming payloads into `ChannelIo::recv`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::consts::{DEFAULT_WINDOW_SIZE as WINDOW, MAX_SEQUENCE};
use crate::packet::{self as pk, DeliveryMethod, PacketProperty};
use crate::relative_sequence;

const MERGE_SIZE_THRESHOLD: usize = 20;
/// `(_windowSize - 1) / 8 + 2` payload bytes + 4 header = 13.
const ACK_PACKET_SIZE: usize = 4 + (WINDOW - 1) / 8 + 2;

/// A received packet handed back to the peer.
pub enum Received {
    /// Reliable packet (full raw packet incl. header) -> peer `AddReliablePacket` (handles fragments).
    Reliable(DeliveryMethod, Vec<u8>),
    /// Sequenced payload: (channel number, method, payload).
    Sequenced(u8, DeliveryMethod, Vec<u8>),
}

/// Per-call context passed down from the peer.
pub struct ChannelIo<'a> {
    pub now: Instant,
    pub mtu: usize,
    pub resend_delay: Duration,
    pub send: &'a mut Vec<Vec<u8>>,
    pub recv: &'a mut Vec<Received>,
}

pub enum Channel {
    Reliable(Box<ReliableChannel>),
    Sequenced(SequencedChannel),
}

impl Channel {
    /// `NetPeer.CreateChannel` mapping: idx % 4 is the delivery method.
    pub fn new(idx: u8) -> Self {
        match idx % 4 {
            0 => Channel::Reliable(Box::new(ReliableChannel::new(false, idx))),
            1 => Channel::Sequenced(SequencedChannel::new(false, idx)),
            2 => Channel::Reliable(Box::new(ReliableChannel::new(true, idx))),
            _ => Channel::Sequenced(SequencedChannel::new(true, idx)),
        }
    }

    pub fn enqueue(&mut self, packet: Vec<u8>) {
        match self {
            Channel::Reliable(c) => c.outgoing.push_back(packet),
            Channel::Sequenced(c) => c.outgoing.push_back(packet),
        }
    }

    pub fn queued(&self) -> usize {
        match self {
            Channel::Reliable(c) => c.outgoing.len(),
            Channel::Sequenced(c) => c.outgoing.len(),
        }
    }

    /// Returns true if the channel must stay in the peer's send queue.
    pub fn send_next_packets(&mut self, io: &mut ChannelIo) -> bool {
        match self {
            Channel::Reliable(c) => c.send_next_packets(io),
            Channel::Sequenced(c) => c.send_next_packets(io),
        }
    }

    /// Returns true if the channel must be (re)added to the peer's send queue.
    pub fn process_packet(&mut self, packet: Vec<u8>, io: &mut ChannelIo) -> bool {
        match self {
            Channel::Reliable(c) => c.process_packet(packet, io),
            Channel::Sequenced(c) => c.process_packet(packet, io),
        }
    }
}

#[derive(Default)]
struct Pending {
    packet: Option<Vec<u8>>,
    sent_at: Option<Instant>,
}

pub struct ReliableChannel {
    id: u8,
    ordered: bool,
    delivery: DeliveryMethod,
    outgoing: VecDeque<Vec<u8>>,
    outgoing_acks: [u8; ACK_PACKET_SIZE],
    pending: [Pending; WINDOW],
    received: Vec<Option<Vec<u8>>>,
    early_received: [bool; WINDOW],
    local_seq: i32,
    remote_seq: i32,
    local_window_start: i32,
    remote_window_start: i32,
    must_send_acks: bool,
}

impl ReliableChannel {
    pub fn new(ordered: bool, id: u8) -> Self {
        let mut acks = [0u8; ACK_PACKET_SIZE];
        acks[0] = PacketProperty::Ack as u8;
        acks[3] = id;
        Self {
            id,
            ordered,
            delivery: if ordered { DeliveryMethod::ReliableOrdered } else { DeliveryMethod::ReliableUnordered },
            outgoing: VecDeque::with_capacity(64),
            outgoing_acks: acks,
            pending: std::array::from_fn(|_| Pending::default()),
            received: if ordered { (0..WINDOW).map(|_| None).collect() } else { Vec::new() },
            early_received: [false; WINDOW],
            local_seq: 0,
            remote_seq: 0,
            local_window_start: 0,
            remote_window_start: 0,
            must_send_acks: false,
        }
    }

    /// `GetNextOutgoingPacket`: merges small queued packets into one `ReliableMerged`.
    fn next_outgoing(&mut self, mtu: usize) -> Vec<u8> {
        let limit = mtu - 4;
        let mut merged: Option<Vec<u8>> = None;
        let mut used = 0usize;
        while let Some(front) = self.outgoing.front() {
            if pk::is_fragmented(front) {
                break;
            }
            let body = front.len() - 4;
            let next = used + 2 + body;
            if (next + MERGE_SIZE_THRESHOLD > limit && used > 0) || next > limit {
                break;
            }
            let m = merged.get_or_insert_with(|| {
                let mut v = Vec::with_capacity(mtu);
                v.extend_from_slice(&[PacketProperty::ReliableMerged as u8, 0, 0, 0]);
                v
            });
            m.extend_from_slice(&(body as u16).to_le_bytes());
            m.extend_from_slice(&front[4..]);
            used += body + 2;
            self.outgoing.pop_front();
        }
        match merged {
            Some(m) => m,
            None => self.outgoing.pop_front().expect("next_outgoing on empty queue"),
        }
    }

    fn process_ack(&mut self, packet: &[u8]) {
        if packet.len() != ACK_PACKET_SIZE {
            return;
        }
        let seq = pk::sequence(packet) as i32;
        let rel = relative_sequence(self.local_window_start, seq);
        if seq >= MAX_SEQUENCE || rel < 0 || rel >= WINDOW as i32 {
            return;
        }
        let mut s = self.local_window_start;
        while s != self.local_seq && relative_sequence(s, seq) < WINDOW as i32 {
            let idx = (s as usize) % WINDOW;
            let byte = 4 + idx / 8;
            let bit = idx % 8;
            if packet[byte] & (1 << bit) != 0 {
                if s == self.local_window_start {
                    self.local_window_start = (self.local_window_start + 1) % MAX_SEQUENCE;
                }
                self.pending[idx] = Pending::default();
            }
            s = (s + 1) % MAX_SEQUENCE;
        }
    }

    fn send_next_packets(&mut self, io: &mut ChannelIo) -> bool {
        if self.must_send_acks {
            self.must_send_acks = false;
            io.send.push(self.outgoing_acks.to_vec());
        }
        while !self.outgoing.is_empty()
            && relative_sequence(self.local_seq, self.local_window_start) < WINDOW as i32
        {
            let mut p = self.next_outgoing(io.mtu);
            pk::set_sequence(&mut p, self.local_seq as u16);
            pk::set_channel_id(&mut p, self.id);
            let slot = &mut self.pending[(self.local_seq as usize) % WINDOW];
            slot.packet = Some(p);
            slot.sent_at = None;
            self.local_seq = (self.local_seq + 1) % MAX_SEQUENCE;
        }
        let mut has_pending = false;
        let mut s = self.local_window_start;
        while s != self.local_seq {
            let slot = &mut self.pending[(s as usize) % WINDOW];
            if let Some(p) = &slot.packet {
                has_pending = true;
                let due = match slot.sent_at {
                    Some(t) => io.now.duration_since(t) >= io.resend_delay,
                    None => true,
                };
                if due {
                    slot.sent_at = Some(io.now);
                    io.send.push(p.clone());
                }
            }
            s = (s + 1) % MAX_SEQUENCE;
        }
        has_pending || self.must_send_acks || !self.outgoing.is_empty()
    }

    /// `ProcessIncomingPacket`: splits `ReliableMerged` into channeled sub-packets.
    fn deliver(&self, packet: Vec<u8>, io: &mut ChannelIo) {
        if pk::property(&packet) == PacketProperty::ReliableMerged as u8 {
            let mut pos = 4;
            while pos + 2 <= packet.len() {
                let n = u16::from_le_bytes([packet[pos], packet[pos + 1]]) as usize;
                pos += 2;
                if n == 0 || pos + n > packet.len() {
                    break;
                }
                let mut sub = Vec::with_capacity(4 + n);
                sub.extend_from_slice(&[PacketProperty::Channeled as u8, 0, 0, pk::channel_id(&packet)]);
                sub.extend_from_slice(&packet[pos..pos + n]);
                pos += n;
                io.recv.push(Received::Reliable(self.delivery, sub));
            }
        } else {
            io.recv.push(Received::Reliable(self.delivery, packet));
        }
    }

    fn process_packet(&mut self, packet: Vec<u8>, io: &mut ChannelIo) -> bool {
        if pk::property(&packet) == PacketProperty::Ack as u8 {
            self.process_ack(&packet);
            return false;
        }
        let seq = pk::sequence(&packet) as i32;
        if seq >= MAX_SEQUENCE {
            return false;
        }
        let rel = relative_sequence(seq, self.remote_window_start);
        if relative_sequence(seq, self.remote_seq) > WINDOW as i32 || rel < 0 || rel >= (WINDOW * 2) as i32 {
            return false;
        }
        if rel >= WINDOW as i32 {
            let new_start = (self.remote_window_start + rel - WINDOW as i32 + 1) % MAX_SEQUENCE;
            pk::set_sequence(&mut self.outgoing_acks, new_start as u16);
            while self.remote_window_start != new_start {
                let idx = (self.remote_window_start as usize) % WINDOW;
                self.outgoing_acks[4 + idx / 8] &= !(1 << (idx % 8));
                self.remote_window_start = (self.remote_window_start + 1) % MAX_SEQUENCE;
            }
        }
        self.must_send_acks = true;
        let idx = (seq as usize) % WINDOW;
        let (byte, bit) = (4 + idx / 8, idx % 8);
        if self.outgoing_acks[byte] & (1 << bit) != 0 {
            // duplicate: only re-ack
            return true;
        }
        self.outgoing_acks[byte] |= 1 << bit;

        if seq == self.remote_seq {
            self.deliver(packet, io);
            self.remote_seq = (self.remote_seq + 1) % MAX_SEQUENCE;
            if self.ordered {
                while let Some(p) = self.received[(self.remote_seq as usize) % WINDOW].take() {
                    self.deliver(p, io);
                    self.remote_seq = (self.remote_seq + 1) % MAX_SEQUENCE;
                }
            } else {
                while self.early_received[(self.remote_seq as usize) % WINDOW] {
                    self.early_received[(self.remote_seq as usize) % WINDOW] = false;
                    self.remote_seq = (self.remote_seq + 1) % MAX_SEQUENCE;
                }
            }
            return true;
        }
        if self.ordered {
            self.received[idx] = Some(packet);
        } else {
            self.early_received[idx] = true;
            self.deliver(packet, io);
        }
        true
    }
}

pub struct SequencedChannel {
    id: u8,
    reliable: bool,
    outgoing: VecDeque<Vec<u8>>,
    local_seq: i32,
    remote_seq: u16,
    last_packet: Option<Vec<u8>>,
    last_send: Option<Instant>,
    must_send_ack: bool,
}

impl SequencedChannel {
    pub fn new(reliable: bool, id: u8) -> Self {
        Self {
            id,
            reliable,
            outgoing: VecDeque::new(),
            local_seq: 0,
            remote_seq: 0,
            last_packet: None,
            last_send: None,
            must_send_ack: false,
        }
    }

    fn send_next_packets(&mut self, io: &mut ChannelIo) -> bool {
        if self.reliable && self.outgoing.is_empty() {
            let due = self.last_send.is_none_or(|t| io.now.duration_since(t) >= io.resend_delay);
            if due {
                if let Some(p) = &self.last_packet {
                    self.last_send = Some(io.now);
                    io.send.push(p.clone());
                }
            }
        } else {
            while let Some(mut p) = self.outgoing.pop_front() {
                self.local_seq = (self.local_seq + 1) % MAX_SEQUENCE;
                pk::set_sequence(&mut p, self.local_seq as u16);
                pk::set_channel_id(&mut p, self.id);
                if self.reliable && self.outgoing.is_empty() {
                    io.send.push(p.clone());
                    self.last_send = Some(io.now);
                    self.last_packet = Some(p);
                } else {
                    io.send.push(p);
                }
            }
        }
        if self.reliable && self.must_send_ack {
            self.must_send_ack = false;
            let mut ack = pk::new_packet(PacketProperty::Ack, 0);
            pk::set_channel_id(&mut ack, self.id);
            pk::set_sequence(&mut ack, self.remote_seq);
            io.send.push(ack);
        }
        self.last_packet.is_some()
    }

    fn process_packet(&mut self, packet: Vec<u8>, io: &mut ChannelIo) -> bool {
        if pk::is_fragmented(&packet) {
            return false;
        }
        if pk::property(&packet) == PacketProperty::Ack as u8 {
            if self.reliable {
                if let Some(lp) = &self.last_packet {
                    if pk::sequence(&packet) == pk::sequence(lp) {
                        self.last_packet = None;
                    }
                }
            }
            return false;
        }
        let seq = pk::sequence(&packet);
        let rel = relative_sequence(seq as i32, self.remote_seq as i32);
        if (seq as i32) < MAX_SEQUENCE && rel > 0 {
            self.remote_seq = seq;
            let method = if self.reliable { DeliveryMethod::ReliableSequenced } else { DeliveryMethod::Sequenced };
            io.recv.push(Received::Sequenced(self.id / 4, method, packet[4..].to_vec()));
        }
        if self.reliable {
            self.must_send_ack = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io<'a>(send: &'a mut Vec<Vec<u8>>, recv: &'a mut Vec<Received>) -> ChannelIo<'a> {
        ChannelIo { now: Instant::now(), mtu: 1024, resend_delay: Duration::from_millis(27), send, recv }
    }

    fn channeled(payload: &[u8]) -> Vec<u8> {
        let mut p = pk::new_packet(PacketProperty::Channeled, payload.len());
        p[4..].copy_from_slice(payload);
        p
    }

    #[test]
    fn reliable_ordered_reorders_and_acks() {
        let (mut tx, mut rx) = (ReliableChannel::new(true, 2), ReliableChannel::new(true, 2));
        let (mut s, mut r) = (Vec::new(), Vec::new());
        for i in 0..3u8 {
            // force separate packets: big payloads defeat merging
            tx.outgoing.push_back(channeled(&vec![i; 600]));
        }
        tx.send_next_packets(&mut io(&mut s, &mut r));
        assert_eq!(s.len(), 3);
        // deliver out of order: 2, 0, 1
        let (mut s2, mut r2) = (Vec::new(), Vec::new());
        for i in [2usize, 0, 1] {
            rx.process_packet(s[i].clone(), &mut io(&mut s2, &mut r2));
        }
        let got: Vec<u8> = r2
            .iter()
            .map(|x| match x {
                Received::Reliable(_, p) => p[4],
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(got, vec![0, 1, 2]);
        // ack back
        let (mut s3, mut r3) = (Vec::new(), Vec::new());
        rx.send_next_packets(&mut io(&mut s3, &mut r3));
        assert_eq!(s3[0].len(), ACK_PACKET_SIZE);
        tx.process_packet(s3[0].clone(), &mut io(&mut s, &mut r));
        assert_eq!(tx.local_window_start, 3);
    }

    #[test]
    fn reliable_merges_small_packets() {
        let mut tx = ReliableChannel::new(true, 2);
        for i in 0..5u8 {
            tx.outgoing.push_back(channeled(&[i, i]));
        }
        let (mut s, mut r) = (Vec::new(), Vec::new());
        tx.send_next_packets(&mut io(&mut s, &mut r));
        assert_eq!(s.len(), 1);
        assert_eq!(pk::property(&s[0]), PacketProperty::ReliableMerged as u8);
        let mut rx = ReliableChannel::new(true, 2);
        let (mut s2, mut r2) = (Vec::new(), Vec::new());
        rx.process_packet(s[0].clone(), &mut io(&mut s2, &mut r2));
        assert_eq!(r2.len(), 5);
    }

    #[test]
    fn sequenced_drops_old() {
        let mut rx = SequencedChannel::new(false, 1);
        let (mut s, mut r) = (Vec::new(), Vec::new());
        let mut p = channeled(&[9]);
        pk::set_sequence(&mut p, 5);
        rx.process_packet(p.clone(), &mut io(&mut s, &mut r));
        pk::set_sequence(&mut p, 3);
        rx.process_packet(p, &mut io(&mut s, &mut r));
        assert_eq!(r.len(), 1);
    }
}
