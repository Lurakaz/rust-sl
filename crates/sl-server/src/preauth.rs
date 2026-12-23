//! Connection request loop (`LiteNetLib4MirrorServer.ConnectionRequestLoop` +
//! `CustomLiteNetLib4MirrorTransport.ProcessConnectionRequest`) and the fixed-tick
//! rate limit clearer, on their own task like the C# request thread.
use crate::shared::{Hooks, Shared};
use sl_auth::keys::CentralKey;
use sl_auth::preauth::{Decision, PreauthConfig, Preauthenticator, RequestCtx};
use sl_netlib::{ConnectionRequest, NetHandle};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

/// Unity `Time.fixedDeltaTime`.
const FIXED_DT: f32 = 0.02;

pub enum PreauthMsg {
    Request(ConnectionRequest),
    /// `CustomLiteNetLib4MirrorTransport.DelayConnections`.
    SetDelayConnections(bool),
    /// Config reload (`ReloadGameConfigs` / `ReloadChallengeOptions`).
    Reload(PreauthConfig),
    /// `VerificationChallenge` and `VerificationResponse`.
    Challenge(String, String),
}

pub fn spawn(cfg: PreauthConfig, shared: Arc<Shared>, key: Arc<CentralKey>, net: NetHandle) -> mpsc::UnboundedSender<PreauthMsg> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let hooks = Hooks(shared.clone());
        let mut pre = Preauthenticator::new(cfg, shared.preauth.clone(), key);
        let mut fixed = tokio::time::interval(Duration::from_secs_f32(FIXED_DT));
        fixed.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    None => break,
                    Some(PreauthMsg::Request(req)) => {
                        let pending = net.pending_requests().await;
                        let ctx = RequestCtx {
                            addr: req.addr,
                            data: &req.data,
                            connected_peers: shared.connected_peers.load(Ordering::Relaxed),
                            pending_requests: pending,
                        };
                        match pre.process(&ctx, &hooks) {
                            Decision::Accept(Some(acc)) => match acc.real_ip {
                                Some(ip) => {
                                    if let Some(peer) = net.accept_wait(req.id).await {
                                        shared.preauth.real_ip_addresses.insert(peer, ip);
                                    }
                                }
                                None => net.accept(req.id),
                            },
                            Decision::Accept(None) => net.accept(req.id),
                            Decision::Reject(d) => net.reject(req.id, d),
                            Decision::RejectForce(d) => net.reject_force(req.id, d),
                        }
                    }
                    Some(PreauthMsg::SetDelayConnections(v)) => pre.set_delay_connections(v, &hooks),
                    Some(PreauthMsg::Reload(c)) => pre.cfg = c,
                    Some(PreauthMsg::Challenge(challenge, response)) => {
                        pre.verification_challenge = Some(challenge);
                        pre.verification_response = Some(response);
                    }
                },
                _ = fixed.tick() => pre.tick(FIXED_DT, &hooks),
            }
        }
    });
    tx
}
