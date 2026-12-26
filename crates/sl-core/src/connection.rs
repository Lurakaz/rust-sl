//! `NetworkConnectionToClient`: per-channel batchers, ping, rtt and ownership sets.
use crate::ema::ExponentialMovingAverage;
use crate::ConnId;
use sl_mirror::Batcher;
use sl_netlib::PeerId;
use std::collections::BTreeSet;
use std::net::SocketAddr;

/// `NetworkTime.PingInterval`.
pub const PING_INTERVAL: f64 = 2.0;
/// `NetworkTime.PingWindowSize`.
pub const PING_WINDOW_SIZE: i32 = 6;

pub struct Connection {
    pub id: ConnId,
    pub peer: PeerId,
    pub addr: SocketAddr,
    /// `IpOverride` (proxy passthrough / real ip).
    pub ip_override: Option<String>,
    pub is_authenticated: bool,
    pub is_ready: bool,
    /// `DummyNetworkConnection`: no transport, sends are dropped and it never observes.
    pub dummy: bool,
    /// `lastMessageTime` (Time.time).
    pub last_message_time: f64,
    /// `identity` (main player object net id).
    pub identity: Option<u32>,
    /// `owned`.
    pub owned: BTreeSet<u32>,
    /// `observing`.
    pub observing: BTreeSet<u32>,
    /// `remoteTimeStamp` of the batch being processed.
    pub remote_time_stamp: f64,
    /// Last `TimeSnapshotMessage` (remote, local) pair. The server-side snapshot
    /// interpolation result (`remoteTimeline`) is not read by the game.
    pub last_time_snapshot: Option<(f64, f64)>,
    pub rtt: ExponentialMovingAverage,
    pub(crate) last_ping_time: f64,
    #[cfg(feature = "test-support")]
    pub enqueue_count: usize,
    pub(crate) batches: [Option<Batcher>; crate::CHANNELS.len()],
    /// The reliable messages of a scene that this client has yet to load.
    pub(crate) reloaded: Option<Batcher>,
    /// Disconnect was requested; waiting for the transport event.
    pub(crate) disconnecting: bool,
}

impl Connection {
    pub(crate) fn new(id: ConnId, peer: PeerId, addr: SocketAddr, now: f64) -> Self {
        Self {
            id,
            peer,
            addr,
            ip_override: None,
            is_authenticated: false,
            is_ready: false,
            dummy: false,
            last_message_time: now,
            identity: None,
            owned: BTreeSet::new(),
            observing: BTreeSet::new(),
            remote_time_stamp: 0.0,
            last_time_snapshot: None,
            rtt: ExponentialMovingAverage::new(PING_WINDOW_SIZE),
            last_ping_time: 0.0,
            #[cfg(feature = "test-support")]
            enqueue_count: 0,
            batches: Default::default(),
            reloaded: None,
            disconnecting: false,
        }
    }

    /// `address` (`IpOverride ?? OriginalIpAddress`).
    pub fn address(&self) -> String {
        self.ip_override.clone().unwrap_or_else(|| self.addr.ip().to_string())
    }

    /// `IsAlive(timeout)`.
    pub fn is_alive(&self, now: f64, timeout: f32) -> bool {
        now - self.last_message_time < timeout as f64
    }
}
