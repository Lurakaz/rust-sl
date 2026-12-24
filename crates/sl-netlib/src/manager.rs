//! Server socket loop. Ports `LiteNetManager.cs` receive path (`HandleMessageReceived`),
//! connection request lifecycle (`ConnectionRequest.cs`, `OnConnectionSolved`), the logic
//! thread (`UpdateLogic`) and the SCP:SL A2S query hook — as one tokio actor task.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};

use crate::a2s;
use crate::consts::{MAX_PACKET_SIZE, POSSIBLE_MTU, PROTOCOL_ID};

/// Hard caps against spoofed-source floods (the C# has none).
const MAX_PENDING_REQUESTS: usize = 4096;
const MAX_A2S_CHALLENGES: usize = 16384;
const A2S_CHALLENGE_TTL: Duration = Duration::from_secs(4);
use crate::packet::{self as pk, ConnectRequestPacket, DeliveryMethod, DisconnectReason, PacketProperty};
use crate::peer::{ConnectRequestResult, ConnectionState, Peer, PeerConfig, PeerId, ShutdownResult, UpdateAction};

pub type RequestId = u64;

/// Transport options (`LiteNetLib4MirrorTransport` defaults).
#[derive(Clone)]
pub struct NetConfig {
    pub bind_v4: Ipv4Addr,
    pub bind_v6: Option<Ipv6Addr>,
    pub port: u16,
    pub update_time_ms: u64,
    pub ping_interval_ms: u32,
    pub disconnect_timeout_ms: u32,
    pub channels_count: u8,
    pub mtu_discovery: bool,
    pub mtu_override: usize,
    pub max_fragments: u16,
    /// Builds the A2S_INFO response (`SteamServerInfo.Serialize`). `None` disables A2S.
    pub a2s_info: Option<Arc<dyn Fn() -> Vec<u8> + Send + Sync>>,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            bind_v4: Ipv4Addr::UNSPECIFIED,
            bind_v6: Some(Ipv6Addr::UNSPECIFIED),
            port: 7777,
            update_time_ms: 5,
            ping_interval_ms: 1000,
            disconnect_timeout_ms: 5000,
            channels_count: 6,
            mtu_discovery: false,
            mtu_override: 0,
            max_fragments: u16::MAX,
            a2s_info: None,
        }
    }
}

/// Pending connection request handed to the application (auth layer).
#[derive(Clone, Debug)]
pub struct ConnectionRequest {
    pub id: RequestId,
    pub addr: SocketAddr,
    /// User data after the LiteNetLib connect header (SCP:SL preauth payload).
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub enum NetEvent {
    ConnectionRequest(ConnectionRequest),
    Connected { peer: PeerId, addr: SocketAddr },
    Receive { peer: PeerId, channel: u8, method: DeliveryMethod, data: Vec<u8> },
    Disconnected { peer: PeerId, reason: DisconnectReason, data: Vec<u8> },
}

#[derive(Clone, Copy, Debug)]
pub struct PeerInfo {
    pub addr: SocketAddr,
    pub ping: i32,
    pub rtt: i32,
    pub mtu: usize,
}

enum Command {
    Send { peer: PeerId, channel: u8, method: DeliveryMethod, data: Arc<[u8]> },
    SendMany { peers: Vec<PeerId>, channel: u8, method: DeliveryMethod, data: Arc<[u8]> },
    Disconnect { peer: PeerId, data: Vec<u8> },
    Accept { id: RequestId, reply: Option<oneshot::Sender<Option<PeerId>>> },
    Reject { id: RequestId, data: Vec<u8>, force: bool },
    PeerInfo { peer: PeerId, reply: oneshot::Sender<Option<PeerInfo>> },
    ConnectedCount { reply: oneshot::Sender<usize> },
    PendingRequests { reply: oneshot::Sender<usize> },
    Stop,
}

/// `NetPeer.Ping` by peer id, for synchronous readers.
type Pings = Arc<std::sync::RwLock<Vec<i32>>>;

/// Cloneable handle to the manager task.
#[derive(Clone)]
pub struct NetHandle {
    tx: mpsc::UnboundedSender<Command>,
    pings: Pings,
}

impl NetHandle {
    /// Queue `data` on `peer`. Errors (not connected / too big) are logged by the task,
    /// matching `LiteNetLib4MirrorServer.Send` swallowing exceptions.
    pub fn send(&self, peer: PeerId, channel: u8, method: DeliveryMethod, data: impl Into<Arc<[u8]>>) {
        let _ = self.tx.send(Command::Send { peer, channel, method, data: data.into() });
    }
    pub fn send_many(&self, peers: Vec<PeerId>, channel: u8, method: DeliveryMethod, data: impl Into<Arc<[u8]>>) {
        let _ = self.tx.send(Command::SendMany { peers, channel, method, data: data.into() });
    }
    pub fn disconnect(&self, peer: PeerId, data: Vec<u8>) {
        let _ = self.tx.send(Command::Disconnect { peer, data });
    }
    pub fn accept(&self, id: RequestId) {
        let _ = self.tx.send(Command::Accept { id, reply: None });
    }
    /// Accept and get the new peer id (`ConnectionRequest.Accept()` return value).
    pub async fn accept_wait(&self, id: RequestId) -> Option<PeerId> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Command::Accept { id, reply: Some(reply) }).ok()?;
        rx.await.ok().flatten()
    }
    /// `Reject` (peer kept to resend Disconnect until acked).
    pub fn reject(&self, id: RequestId, data: Vec<u8>) {
        let _ = self.tx.send(Command::Reject { id, data, force: false });
    }
    /// `RejectForce` (single Disconnect datagram, no state kept).
    pub fn reject_force(&self, id: RequestId, data: Vec<u8>) {
        let _ = self.tx.send(Command::Reject { id, data, force: true });
    }
    /// `LiteNetLib4MirrorServer.Peers[peer].Ping` in milliseconds.
    pub fn peer_ping(&self, peer: PeerId) -> Option<i32> {
        self.pings.read().ok()?.get(usize::try_from(peer).ok()?).copied()
    }
    pub async fn peer_info(&self, peer: PeerId) -> Option<PeerInfo> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(Command::PeerInfo { peer, reply }).ok()?;
        rx.await.ok().flatten()
    }
    pub async fn connected_count(&self) -> usize {
        let (reply, rx) = oneshot::channel();
        if self.tx.send(Command::ConnectedCount { reply }).is_err() {
            return 0;
        }
        rx.await.unwrap_or(0)
    }
    pub async fn pending_requests(&self) -> usize {
        let (reply, rx) = oneshot::channel();
        if self.tx.send(Command::PendingRequests { reply }).is_err() {
            return 0;
        }
        rx.await.unwrap_or(0)
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
}

struct PendingRequest {
    packet: ConnectRequestPacket,
}

pub struct NetManager {
    cfg: NetConfig,
    peer_cfg: PeerConfig,
    sock4: UdpSocket,
    sock6: Option<UdpSocket>,
    peers: Vec<Option<Peer>>,
    by_addr: HashMap<SocketAddr, PeerId>,
    free_ids: VecDeque<PeerId>,
    last_peer_id: PeerId,
    connected: usize,
    requests: HashMap<SocketAddr, PendingRequest>,
    request_ids: HashMap<RequestId, SocketAddr>,
    next_request: RequestId,
    challenges: HashMap<SocketAddr, (u32, Instant)>,
    events: mpsc::UnboundedSender<NetEvent>,
    cmds: mpsc::UnboundedReceiver<Command>,
    out: Vec<(SocketAddr, Vec<u8>)>,
    pings: Pings,
}

impl NetManager {
    /// Binds sockets and spawns the actor. Returns the command handle and event stream.
    pub async fn start(cfg: NetConfig) -> std::io::Result<(NetHandle, mpsc::UnboundedReceiver<NetEvent>)> {
        let (manager, handle, events) = Self::bind(cfg)?;
        tokio::spawn(manager.run());
        Ok((handle, events))
    }

    fn bind(cfg: NetConfig) -> std::io::Result<(Self, NetHandle, mpsc::UnboundedReceiver<NetEvent>)> {
        let sock4 = bind_udp(SocketAddr::new(IpAddr::V4(cfg.bind_v4), cfg.port))?;
        let sock6 = match cfg.bind_v6 {
            Some(a) => match bind_udp(SocketAddr::new(IpAddr::V6(a), cfg.port)) {
                Ok(s) => Some(s),
                Err(e) => {
                    tracing::warn!("IPv6 bind failed, continuing IPv4-only: {e}");
                    None
                }
            },
            None => None,
        };
        let (ctx, crx) = mpsc::unbounded_channel();
        let (etx, erx) = mpsc::unbounded_channel();
        let peer_cfg = PeerConfig {
            channels_count: cfg.channels_count,
            mtu_discovery: cfg.mtu_discovery,
            mtu_override: cfg.mtu_override,
            max_fragments: cfg.max_fragments,
        };
        let pings = Pings::default();
        let mgr = NetManager {
            cfg,
            peer_cfg,
            sock4,
            sock6,
            peers: Vec::new(),
            by_addr: HashMap::new(),
            free_ids: VecDeque::new(),
            last_peer_id: 0,
            connected: 0,
            requests: HashMap::new(),
            request_ids: HashMap::new(),
            next_request: 1,
            challenges: HashMap::new(),
            events: etx,
            cmds: crx,
            out: Vec::new(),
            pings: pings.clone(),
        };
        Ok((mgr, NetHandle { tx: ctx, pings }, erx))
    }

    async fn run(mut self) {
        // One byte over the max so oversize datagrams are detectable and dropped
        // (LiteNetLib's receive buffer is exactly MaxPacketSize).
        let mut buf4 = vec![0u8; MAX_PACKET_SIZE + 1];
        let mut buf6 = vec![0u8; MAX_PACKET_SIZE + 1];
        let mut tick = tokio::time::interval(Duration::from_millis(self.cfg.update_time_ms));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last = Instant::now();
        loop {
            tokio::select! {
                r = self.sock4.recv_from(&mut buf4) => match r {
                    Ok((n, from)) if n <= MAX_PACKET_SIZE => self.on_datagram(buf4[..n].to_vec(), from),
                    Ok(_) => {}
                    Err(e) => tracing::debug!("recv v4: {e}"),
                },
                r = recv_opt(&self.sock6, &mut buf6) => match r {
                    Ok((n, from)) if n <= MAX_PACKET_SIZE => self.on_datagram(buf6[..n].to_vec(), from),
                    Ok(_) => {}
                    Err(e) => tracing::debug!("recv v6: {e}"),
                },
                _ = tick.tick() => {
                    let now = Instant::now();
                    let dt = (now - last).as_secs_f32() * 1000.0;
                    last = now;
                    self.update(dt.max(0.001), now);
                }
                c = self.cmds.recv() => match c {
                    Some(Command::Stop) | None => break,
                    Some(c) => self.on_command(c),
                },
            }
            self.flush().await;
        }
        // graceful: tell every connected peer we are leaving
        for p in self.peers.iter_mut().flatten() {
            if p.state == ConnectionState::Connected {
                p.shutdown(&[], false);
            }
        }
        self.collect_outboxes();
        self.flush().await;
    }

    fn update(&mut self, dt: f32, now: Instant) {
        let timeout = self.cfg.disconnect_timeout_ms as f32;
        let ping = self.cfg.ping_interval_ms as f32;
        let mut remove = Vec::new();
        let mut timed_out = Vec::new();
        for p in self.peers.iter_mut().flatten() {
            if p.state == ConnectionState::Disconnected && p.time_since_last_packet > timeout {
                remove.push(p.id);
                continue;
            }
            if let UpdateAction::Timeout = p.update(dt, now, timeout, ping) {
                timed_out.push(p.id);
            }
        }
        if let Ok(mut pings) = self.pings.write() {
            pings.clear();
            pings.extend(self.peers.iter().map(|p| p.as_ref().map_or(0, Peer::ping)));
        }
        for id in timed_out {
            self.disconnect_peer(id, DisconnectReason::Timeout, true, &[], Vec::new());
        }
        for id in remove {
            self.remove_peer(id);
        }
        self.challenges.retain(|_, (_, t)| now.duration_since(*t) < A2S_CHALLENGE_TTL);
        self.collect_outboxes();
    }

    fn collect_outboxes(&mut self) {
        for p in self.peers.iter_mut().flatten() {
            for d in p.outbox.drain(..) {
                self.out.push((p.addr, d));
            }
            for d in p.inbox.drain(..) {
                let _ = self.events.send(NetEvent::Receive { peer: p.id, channel: d.channel, method: d.method, data: d.data });
            }
        }
    }

    fn drain_peer(&mut self, id: PeerId) {
        if let Some(Some(p)) = self.peers.get_mut(id as usize) {
            for d in p.outbox.drain(..) {
                self.out.push((p.addr, d));
            }
            for d in p.inbox.drain(..) {
                let _ = self.events.send(NetEvent::Receive { peer: p.id, channel: d.channel, method: d.method, data: d.data });
            }
        }
    }

    /// Non-blocking send of everything queued. A full socket buffer drops the datagram
    /// (UDP semantics; reliable channels resend) instead of stalling the actor.
    async fn flush(&mut self) {
        for (addr, data) in self.out.drain(..) {
            let sock = match (addr, &self.sock6) {
                (SocketAddr::V6(_), Some(s6)) => s6,
                _ => &self.sock4,
            };
            if let Err(e) = sock.try_send_to(&data, addr) {
                tracing::trace!("send to {addr}: {e}");
            }
        }
    }

    #[inline]
    fn raw(&mut self, addr: SocketAddr, data: Vec<u8>) {
        self.out.push((addr, data));
    }

    fn next_peer_id(&mut self) -> PeerId {
        if let Some(id) = self.free_ids.pop_front() {
            return id;
        }
        let id = self.last_peer_id;
        self.last_peer_id += 1;
        id
    }

    fn add_peer(&mut self, p: Peer) {
        let id = p.id as usize;
        if id >= self.peers.len() {
            self.peers.resize_with((id + 1).next_power_of_two().max(32), || None);
        }
        self.by_addr.insert(p.addr, p.id);
        self.peers[id] = Some(p);
    }

    fn remove_peer(&mut self, id: PeerId) {
        if let Some(slot) = self.peers.get_mut(id as usize) {
            if let Some(p) = slot.take() {
                if self.by_addr.get(&p.addr) == Some(&id) {
                    self.by_addr.remove(&p.addr);
                }
                self.free_ids.push_back(id);
            }
        }
    }

    /// `LiteNetManager.DisconnectPeer`.
    fn disconnect_peer(&mut self, id: PeerId, reason: DisconnectReason, force: bool, data: &[u8], event_data: Vec<u8>) {
        let Some(Some(p)) = self.peers.get_mut(id as usize) else { return };
        match p.shutdown(data, force) {
            ShutdownResult::None => return,
            ShutdownResult::WasConnected => self.connected = self.connected.saturating_sub(1),
            ShutdownResult::Success => {}
        }
        self.drain_peer(id);
        let _ = self.events.send(NetEvent::Disconnected { peer: id, reason, data: event_data });
    }

    fn on_command(&mut self, c: Command) {
        match c {
            Command::Send { peer, channel, method, data } => self.send_to(peer, channel, method, &data),
            Command::SendMany { peers, channel, method, data } => {
                for p in peers {
                    self.send_to(p, channel, method, &data);
                }
            }
            Command::Disconnect { peer, data } => {
                self.disconnect_peer(peer, DisconnectReason::DisconnectPeerCalled, false, &data, Vec::new())
            }
            Command::Accept { id, reply } => {
                let r = self.solve(id, Solve::Accept);
                if let Some(tx) = reply {
                    let _ = tx.send(r);
                }
            }
            Command::Reject { id, data, force } => {
                self.solve(id, if force { Solve::RejectForce(data) } else { Solve::Reject(data) });
            }
            Command::PeerInfo { peer, reply } => {
                let info = self.peers.get(peer as usize).and_then(|p| p.as_ref()).map(|p| PeerInfo {
                    addr: p.addr,
                    ping: p.ping(),
                    rtt: p.round_trip_time(),
                    mtu: p.mtu(),
                });
                let _ = reply.send(info);
            }
            Command::ConnectedCount { reply } => {
                let _ = reply.send(self.connected);
            }
            Command::PendingRequests { reply } => {
                let _ = reply.send(self.requests.len());
            }
            Command::Stop => {}
        }
    }

    fn send_to(&mut self, peer: PeerId, channel: u8, method: DeliveryMethod, data: &[u8]) {
        if let Some(Some(p)) = self.peers.get_mut(peer as usize) {
            if let Err(e) = p.send(data, channel, method) {
                tracing::debug!("send to peer {peer} failed: {e}");
            }
        }
    }

    /// `OnConnectionSolved`.
    fn solve(&mut self, id: RequestId, how: Solve) -> Option<PeerId> {
        let addr = self.request_ids.remove(&id)?;
        let req = self.requests.remove(&addr)?;
        let pkt = req.packet;
        match how {
            Solve::RejectForce(data) => {
                if !data.is_empty() {
                    let mut d = pk::make_disconnect(pkt.connection_number, pkt.connection_time, &[]);
                    if d.len() + data.len() >= POSSIBLE_MTU[0] {
                        tracing::error!("[Peer] Disconnect additional data size more than MTU!");
                    } else {
                        d.extend_from_slice(&data);
                    }
                    self.raw(addr, d);
                }
                None
            }
            Solve::Reject(data) => {
                if let Some(&existing) = self.by_addr.get(&addr) {
                    return Some(existing);
                }
                let pid = self.next_peer_id();
                let p = Peer::rejected(pid, addr, &pkt, &data, &self.peer_cfg);
                self.add_peer(p);
                self.drain_peer(pid);
                Some(pid)
            }
            Solve::Accept => {
                if let Some(&existing) = self.by_addr.get(&addr) {
                    return Some(existing);
                }
                let pid = self.next_peer_id();
                let p = Peer::accepted(pid, addr, &pkt, &self.peer_cfg);
                self.add_peer(p);
                self.drain_peer(pid);
                self.connected += 1;
                let _ = self.events.send(NetEvent::Connected { peer: pid, addr });
                Some(pid)
            }
        }
    }

    /// `ProcessConnectRequest` (manager side).
    fn process_connect_request(&mut self, addr: SocketAddr, existing: Option<PeerId>, mut req: ConnectRequestPacket) {
        if let Some(pid) = existing {
            let (res, old_num) = {
                let p = self.peers[pid as usize].as_mut().unwrap();
                (p.process_connect_request(&req), p.connect_num)
            };
            match res {
                ConnectRequestResult::None => {
                    self.drain_peer(pid);
                    return;
                }
                ConnectRequestResult::Reconnection => {
                    self.disconnect_peer(pid, DisconnectReason::Reconnect, true, &[], Vec::new());
                    self.remove_peer(pid);
                }
                ConnectRequestResult::NewConnection => self.remove_peer(pid),
            }
            req.connection_number = (old_num + 1) % 4;
        }
        if let Some(pending) = self.requests.get_mut(&addr) {
            // ConnectionRequest.UpdateRequest
            let cur = &pending.packet;
            if req.connection_time >= cur.connection_time
                && (req.connection_time != cur.connection_time || req.connection_number != cur.connection_number)
            {
                pending.packet = req;
            }
            return;
        }
        if self.requests.len() >= MAX_PENDING_REQUESTS {
            return;
        }
        let id = self.next_request;
        self.next_request += 1;
        let data = req.data.clone();
        self.requests.insert(addr, PendingRequest { packet: req });
        self.request_ids.insert(id, addr);
        let _ = self.events.send(NetEvent::ConnectionRequest(ConnectionRequest { id, addr, data }));
    }

    /// `HandleMessageReceived`.
    fn on_datagram(&mut self, p: Vec<u8>, from: SocketAddr) {
        if p.is_empty() {
            return;
        }
        if !pk::verify(&p) {
            self.on_unverified(&p, from);
            return;
        }
        let prop = PacketProperty::from_u8(pk::property(&p)).unwrap();
        match prop {
            PacketProperty::ConnectRequest => {
                if ConnectRequestPacket::protocol_id(&p) != PROTOCOL_ID {
                    self.raw(from, pk::new_packet(PacketProperty::InvalidProtocol, 0));
                    return;
                }
            }
            // Broadcast / unconnected / NAT are disabled on the SCP:SL server.
            PacketProperty::Broadcast | PacketProperty::UnconnectedMessage | PacketProperty::NatMessage => return,
            _ => {}
        }
        let existing = self.by_addr.get(&from).copied();
        match prop {
            PacketProperty::ConnectRequest => {
                if let Some(req) = ConnectRequestPacket::parse(&p) {
                    self.process_connect_request(from, existing, req);
                }
            }
            PacketProperty::PeerNotFound => match existing {
                Some(pid) => {
                    let p_ref = self.peers[pid as usize].as_mut().unwrap();
                    if p_ref.state == ConnectionState::Connected {
                        if p.len() == 1 {
                            p_ref.reset_mtu_external(&self.peer_cfg);
                            let pkt = pk::make_network_changed(p_ref.connect_time, p_ref.connect_num, p_ref.remote_id);
                            self.raw(from, pkt);
                        } else if p.len() == 2 && p[1] == 1 {
                            self.disconnect_peer(pid, DisconnectReason::PeerNotFound, true, &[], Vec::new());
                        }
                    }
                }
                None => {
                    if p.len() > 1 {
                        // AllowPeerAddressChange is false on the server.
                        let mut r = pk::new_packet(PacketProperty::PeerNotFound, 1);
                        r[1] = 1;
                        self.raw(from, r);
                    }
                }
            },
            PacketProperty::InvalidProtocol | PacketProperty::ConnectAccept => {}
            PacketProperty::Disconnect => {
                if let Some(pid) = existing {
                    let valid = self.peers[pid as usize].as_ref().unwrap().is_valid_disconnect(&p);
                    if !valid {
                        return;
                    }
                    self.disconnect_peer(pid, DisconnectReason::RemoteConnectionClose, true, &[], p[9..].to_vec());
                }
                self.raw(from, pk::new_packet(PacketProperty::ShutdownOk, 0));
            }
            _ => match existing {
                Some(pid) => {
                    let now = Instant::now();
                    if let Some(Some(peer)) = self.peers.get_mut(pid as usize) {
                        peer.process_packet(p, now, &self.peer_cfg);
                    }
                    self.drain_peer(pid);
                }
                None => self.raw(from, pk::new_packet(PacketProperty::PeerNotFound, 0)),
            },
        }
    }

    /// Steam A2S_INFO with challenge (SCP:SL addition inside `HandleMessageReceived`).
    fn on_unverified(&mut self, p: &[u8], from: SocketAddr) {
        let Some(info) = self.cfg.a2s_info.clone() else { return };
        if !p.starts_with(&[0xFF, 0xFF, 0xFF, 0xFF, a2s::A2S_INFO_HEADER]) {
            return;
        }
        let now = Instant::now();
        if self.challenges.get(&from).is_some_and(|(_, t)| now.duration_since(*t) >= A2S_CHALLENGE_TTL) {
            self.challenges.remove(&from);
        }
        if let Some(&(challenge, _)) = self.challenges.get(&from) {
            if a2s::extract_challenge(p) == Some(challenge) {
                self.challenges.remove(&from);
                self.raw(from, info());
            } else {
                tracing::debug!("[NM] DataReceived: bad! Expected Challenge was not received.");
            }
            return;
        }
        if self.challenges.len() >= MAX_A2S_CHALLENGES {
            self.challenges.retain(|_, (_, t)| now.duration_since(*t) < A2S_CHALLENGE_TTL);
            if self.challenges.len() >= MAX_A2S_CHALLENGES {
                return;
            }
        }
        let challenge: u32 = rand::random::<u32>() & 0x7FFF_FFFF; // Random.Next(): non-negative int
        self.challenges.insert(from, (challenge, now));
        self.raw(from, a2s::challenge_packet(challenge));
    }
}

enum Solve {
    Accept,
    Reject(Vec<u8>),
    RejectForce(Vec<u8>),
}

async fn recv_opt(s: &Option<UdpSocket>, buf: &mut [u8]) -> std::io::Result<(usize, SocketAddr)> {
    match s {
        Some(s) => s.recv_from(buf).await,
        None => std::future::pending().await,
    }
}

/// UDP socket with LiteNetLib's options: 1 MiB buffers, v6-only for the IPv6 socket.
fn bind_udp(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::for_address(addr), Type::DGRAM, Some(Protocol::UDP))?;
    if addr.is_ipv6() {
        s.set_only_v6(true)?;
    }
    let _ = s.set_recv_buffer_size(crate::consts::SOCKET_BUFFER_SIZE);
    let _ = s.set_send_buffer_size(crate::consts::SOCKET_BUFFER_SIZE);
    s.set_nonblocking(true)?;
    s.bind(&addr.into())?;
    #[cfg(windows)]
    disable_udp_connreset(&s);
    UdpSocket::from_std(s.into())
}

/// `SIO_UDP_CONNRESET` off, as LiteNetLib does on Windows, so ICMP port-unreachable
/// does not surface as recv errors.
#[cfg(windows)]
fn disable_udp_connreset(s: &socket2::Socket) {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{WSAIoctl, SOCKET};
    const SIO_UDP_CONNRESET: u32 = 0x9800_000C;
    let off: u32 = 0;
    let mut returned: u32 = 0;
    // SAFETY: valid socket handle owned by `s`; in-buffer is a live u32; no out-buffer/overlapped.
    let rc = unsafe {
        WSAIoctl(
            s.as_raw_socket() as SOCKET,
            SIO_UDP_CONNRESET,
            &off as *const u32 as *const _,
            4,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
            None,
        )
    };
    if rc != 0 {
        tracing::debug!("SIO_UDP_CONNRESET failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};

    /// A packet of some kind with plausible fields, damaged now and then.
    fn hostile_packet(rng: &mut StdRng, time: i64, sequence: u16) -> Vec<u8> {
        let mut p = match rng.gen_range(0..12) {
            0 => {
                let mut p = pk::new_packet(PacketProperty::ConnectRequest, 16 + rng.gen_range(0..20));
                p[1..5].copy_from_slice(&PROTOCOL_ID.to_le_bytes());
                p[5..13].copy_from_slice(&(time + rng.gen_range(-1..2)).to_le_bytes());
                p[17] = *[16, 28, 0, 255].choose(rng).unwrap();
                p
            }
            1 => pk::make_disconnect(rng.gen_range(0..4), time, &[7; 3]),
            2 => {
                let size = *[576, 1024, 1200, 1432, 1460, 1500].choose(rng).unwrap();
                let mut p = vec![0; size];
                p[0] = *[PacketProperty::MtuCheck as u8, PacketProperty::MtuOk as u8].choose(rng).unwrap();
                p[1..5].copy_from_slice(&(size as i32).to_le_bytes());
                p[size - 4..].copy_from_slice(&(size as i32).to_le_bytes());
                p
            }
            3 | 4 => {
                // Several packets in one, by the lengths they claim.
                let kind = *[PacketProperty::Merged, PacketProperty::ReliableMerged].choose(rng).unwrap();
                let mut p = pk::new_packet(kind, 0);
                for _ in 0..rng.gen_range(0..4) {
                    let inner = hostile_packet(rng, time, sequence);
                    let claimed = if rng.gen_bool(0.9) { inner.len() as u16 } else { rng.gen() };
                    p.extend(claimed.to_le_bytes());
                    p.extend(inner);
                }
                p
            }
            _ => {
                let mut p: Vec<u8> = (0..rng.gen_range(1..80)).map(|_| rng.gen()).collect();
                p[0] = rng.gen_range(0..20) | if rng.gen_bool(0.2) { 0x80 } else { 0 };
                if p.len() >= 10 {
                    pk::set_fragment_header(&mut p, rng.gen_range(0..3), rng.gen_range(0..4), rng.gen_range(0..4));
                }
                p
            }
        };
        if p.len() >= 4 && p[0] & 0x1f < 4 {
            pk::set_sequence(&mut p, sequence.wrapping_add_signed(rng.gen_range(-70..200)));
            pk::set_channel_id(&mut p, rng.gen_range(0..30));
        }
        if rng.gen_bool(0.1) {
            p.truncate(rng.gen_range(0..=p.len()));
        }
        if rng.gen_bool(0.1) && !p.is_empty() {
            let at = rng.gen_range(0..p.len());
            p[at] = rng.gen();
        }
        p
    }

    /// A panic here ends the process in a release build, before anyone has authenticated.
    #[tokio::test]
    async fn no_datagram_ends_the_process() {
        let config = NetConfig { bind_v4: Ipv4Addr::LOCALHOST, bind_v6: None, port: 0, a2s_info: Some(Arc::new(Vec::new)), ..Default::default() };
        let (mut manager, _handle, mut events) = NetManager::bind(config).unwrap();
        let mut rng = StdRng::seed_from_u64(1);
        let (mut connected, mut received) = (0, 0);
        let mut now = Instant::now();
        for step in 0..200_000_u32 {
            let from = SocketAddr::from(([192, 0, 2, rng.gen_range(1..9)], 1000));
            let packet = hostile_packet(&mut rng, 1 + i64::from(step / 5000), (step / 40) as u16);
            manager.on_datagram(packet, from);
            if step % 20 == 0 {
                now += Duration::from_millis(15);
                manager.update(15., now);
            }
            while let Ok(event) = events.try_recv() {
                match event {
                    NetEvent::ConnectionRequest(request) => {
                        let how = if rng.gen_bool(0.9) { Solve::Accept } else { Solve::Reject(vec![1; 9]) };
                        manager.solve(request.id, how);
                    }
                    NetEvent::Connected { peer, .. } => {
                        connected += 1;
                        for method in [DeliveryMethod::ReliableOrdered, DeliveryMethod::Sequenced, DeliveryMethod::ReliableSequenced] {
                            manager.send_to(peer, rng.gen_range(0..6), method, &[3; 900]);
                        }
                    }
                    NetEvent::Receive { .. } => received += 1,
                    NetEvent::Disconnected { .. } => {}
                }
            }
            manager.out.clear();
        }
        assert!(connected > 50 && received > 1000, "{connected} {received}");
    }
}
