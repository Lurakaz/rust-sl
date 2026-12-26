//! TeslaGate and TeslaGateController (server side).
//!
//! The gate only plays the animation: clients detect their own hit and send
//! `TeslaHitMsg`, which the controller turns into a `TeslaDamageHandler`.
use crate::{
    damage::{DamageHandler, Footprint, Kind},
    roles::RoleTypeId as Role,
    world::Behaviour,
    World,
};
use sl_core::{Server, RELIABLE};
use sl_mirror::{rpc::function_hash, sync, NetworkWriter, Result};
use sl_plugin::{api::{Player, Tesla}, events::TeslaTriggering};

// Serialized TeslaGate fields, identical in every gate prefab
// (resources.assets 85557/85558, sharedassets2 391456/392873/412250).
pub(crate) const SIZE_OF_TRIGGER: f32 = 5.1;
pub(crate) const DISTANCE_TO_IDLE: f32 = 6.55;
pub(crate) const WINDUP_TIME: f32 = 0.75;
pub(crate) const COOLDOWN_TIME: f32 = 1.0;

pub(crate) const DO_IDLE: &str = "System.Void TeslaGate::RpcDoIdle()";
pub(crate) const DONE_IDLING: &str = "System.Void TeslaGate::RpcDoneIdling()";
pub(crate) const PLAY_ANIMATION: &str = "System.Void TeslaGate::RpcPlayAnimation(TeslaGate/TriggerReason)";
pub(crate) const INSTANT_BURST: &str = "System.Void TeslaGate::RpcInstantBurst(TeslaGate/TriggerReason)";

/// TeslaGate.TriggerReason.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TriggerReason {
    None = 0,
    PlayerTriggering = 1,
    Scp079 = 2,
    Scp2176 = 3,
    Custom = 4,
}

/// The `[SyncVar] float InactiveTime` (dirty bit 1).
#[derive(Default)]
pub(crate) struct TeslaState {
    pub inactive_time: f32,
}
impl Behaviour for TeslaState {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        sync::write_sync_vars(w, initial, 1, dirty, |_, w| {
            w.write_f32(self.inactive_time);
            Ok(())
        })
    }
}

pub(crate) struct Gate {
    pub net_id: u32,
    pub component: usize,
    /// `transform.position`, cached like TeslaGate.Position.
    pub position: [f32; 3],
    /// Seconds left in ServerSideWaitForAnimation; `InProgress` while positive.
    pub progress: f32,
    /// `isIdling`, flipped by the host's own copy of RpcDoIdle/RpcDoneIdling.
    pub idling: bool,
    /// `TantrumsToBeDestroyed`, sizzled when the windup ends.
    pub tantrums: Vec<u32>,
}
impl Gate {
    pub fn in_progress(&self) -> bool {
        self.progress > 0.
    }
}

#[derive(Default)]
pub(crate) struct Teslas {
    pub gates: Vec<Gate>,
}
impl Teslas {
    pub fn register(&mut self, net_id: u32, component: usize, position: [f32; 3]) {
        self.gates.push(Gate {
            net_id,
            component,
            position,
            progress: 0.,
            idling: false,
            tantrums: Vec::new(),
        });
    }
    pub fn find(&self, net_id: u32, component: u8) -> Option<usize> {
        self.gates
            .iter()
            .position(|g| g.net_id == net_id && g.component == usize::from(component))
    }
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
}

impl World {
    fn tesla_rpc(&self, srv: &mut Server, index: usize, name: &str, reason: Option<TriggerReason>) {
        let gate = &self.teslas.gates[index];
        let payload: &[u8] = match reason {
            Some(r) => &[r as u8],
            None => &[],
        };
        srv.send_rpc(gate.net_id, gate.component as u8, function_hash(name), payload, RELIABLE, true);
    }

    /// FPC position of a living FPC role, or `None` for non-FPC roles.
    fn tesla_fpc_position(&self, srv: &Server, id: u32) -> Option<[f32; 3]> {
        if !self.movement.active(id) {
            return None;
        }
        srv.identity(id).map(|i| i.position)
    }

    /// TeslaGate.PlayerInRange.
    fn tesla_player_in_range(&self, srv: &Server, id: u32, gate: &Gate) -> bool {
        let Some(role) = self.current_role(id).map(|r| r.role) else { return false };
        // ITeslaControllerRole.CanActivateShock.
        match role {
            // Scp079Role.CanActivateShock is a get-only auto-property left false.
            Role::Scp079 => return false,
            Role::Scp106 if self.scp106_submerged(id) => return false,
            _ => {}
        }
        self.tesla_fpc_position(srv, id)
            .is_some_and(|p| distance(gate.position, p) < SIZE_OF_TRIGGER)
    }

    /// TeslaGate.IsInIdleRange(ReferenceHub).
    fn tesla_idle_range(&self, srv: &Server, id: u32, gate: &Gate) -> bool {
        let Some(role) = self.current_role(id).map(|r| r.role) else { return false };
        if !role.is_alive() {
            return false;
        }
        match role {
            Role::Scp079 => self.computer_idle_range(id, gate.position),
            Role::Scp106 if self.motor_stalking(id) => false,
            _ => self
                .tesla_fpc_position(srv, id)
                .is_some_and(|p| distance(gate.position, p) < DISTANCE_TO_IDLE),
        }
    }

    /// TeslaGateController.FixedUpdate on the server.
    pub(crate) fn update_teslas(&mut self, srv: &mut Server, dt: f32) {
        if self.teslas.gates.is_empty() {
            return;
        }
        let hubs = self.hub_ids();
        for index in 0..self.teslas.gates.len() {
            // ServerSideWaitForAnimation runs as its own coroutine.
            let gate = &mut self.teslas.gates[index];
            let before = gate.progress;
            gate.progress = (gate.progress - dt).max(0.);
            // ServerSideWaitForAnimation: TantrumsToBeDestroyed after windupTime.
            if before > COOLDOWN_TIME && gate.progress <= COOLDOWN_TIME && !gate.tantrums.is_empty() {
                let tantrums = std::mem::take(&mut gate.tantrums);
                for net in tantrums {
                    self.destroy_tantrum(srv, net, true);
                }
            }
            let (n, c) = (self.teslas.gates[index].net_id, self.teslas.gates[index].component);
            let inactive = self.get::<TeslaState>(n, c).map_or(0., |s| s.inactive_time);
            if inactive > 0. {
                self.edit::<TeslaState>(n, c, 1).inactive_time = (inactive - dt).max(0.);
                continue;
            }
            let gate = &self.teslas.gates[index];
            let mut idle = false;
            // Everybody close enough, if plugins want to choose.
            let choose = self.wants::<TeslaTriggering>();
            let mut near = Vec::new();
            for &id in &hubs {
                if !self.current_role(id).is_some_and(|r| r.role.is_alive()) {
                    continue;
                }
                if !idle {
                    idle = self.tesla_idle_range(srv, id, gate);
                }
                if (choose || near.is_empty()) && !gate.in_progress() && self.tesla_player_in_range(srv, id, gate) {
                    near.push(id);
                }
            }
            let tesla = Tesla(index as u32);
            for player in near.into_iter().map(Player) {
                if allowed!(self, srv, TeslaTriggering { player, tesla }) {
                    self.tesla_server_side_code(srv, index);
                    tell!(self, srv, TeslaTriggered { player, tesla });
                    break;
                }
            }
            if idle != self.teslas.gates[index].idling {
                self.teslas.gates[index].idling = idle;
                let name = if idle { DO_IDLE } else { DONE_IDLING };
                self.tesla_rpc(srv, index, name, None);
            }
        }
    }

    /// TeslaGate.ServerSideCode.
    pub(crate) fn tesla_server_side_code(&mut self, srv: &mut Server, index: usize) {
        if self.teslas.gates[index].in_progress() {
            return;
        }
        self.teslas.gates[index].progress = WINDUP_TIME + COOLDOWN_TIME;
        self.tesla_rpc(srv, index, PLAY_ANIMATION, Some(TriggerReason::PlayerTriggering));
    }

    /// Scp173TantrumAbility: every gate whose idle range holds the owner.
    pub(crate) fn register_tantrum_with_teslas(&mut self, srv: &Server, owner: u32, net: u32) {
        for index in 0..self.teslas.gates.len() {
            if self.tesla_idle_range(srv, owner, &self.teslas.gates[index]) {
                self.teslas.gates[index].tantrums.push(net);
            }
        }
    }

    /// TeslaGate.RpcInstantBurst, used by SCP-079's tesla ability and SCP-2176.
    /// Does not touch InProgress, like the original.
    pub(crate) fn tesla_instant_burst(&mut self, srv: &mut Server, index: usize, reason: TriggerReason) {
        self.tesla_rpc(srv, index, INSTANT_BURST, Some(reason));
    }

    /// `NetworkInactiveTime` setter (SCP-2176 overload, SCP-079 hooks, admin tools).
    pub(crate) fn set_tesla_inactive(&mut self, index: usize, seconds: f32) {
        let gate = &self.teslas.gates[index];
        let (n, c) = (gate.net_id, gate.component);
        if self.get::<TeslaState>(n, c).is_some_and(|s| s.inactive_time != seconds) {
            self.edit::<TeslaState>(n, c, 1).inactive_time = seconds;
        }
    }

    /// Scp2176Projectile.ServerOverloadTesla (gate part only).
    pub(crate) fn tesla_overload(&mut self, srv: &mut Server, index: usize, lockdown: f32) {
        let gate = &self.teslas.gates[index];
        let current = self.get::<TeslaState>(gate.net_id, gate.component).map_or(0., |s| s.inactive_time);
        self.set_tesla_inactive(index, if current > 0. { 0.1 } else { lockdown - 1. });
        self.tesla_instant_burst(srv, index, TriggerReason::Scp2176);
        if self.teslas.gates[index].idling {
            self.teslas.gates[index].idling = false;
            self.tesla_rpc(srv, index, DONE_IDLING, None);
        }
    }

    /// TeslaGateController.ServerReceiveMessage.
    pub(crate) fn receive_tesla_hit(
        &mut self,
        srv: &mut Server,
        id: u32,
        gate: Option<sl_mirror::NetworkBehaviourRef>,
        reason: u8,
    ) {
        let Some(conn) = self.sessions.get(&id).map(|s| s.conn) else { return };
        let index = gate.and_then(|g| self.teslas.find(g.net_id, g.component_index));
        let Some(index) = index else {
            self.sessions.get_mut(&id).unwrap().channel.console(
                srv,
                conn,
                "red#Received non-existing tesla gate!",
            );
            return;
        };
        let position = srv.identity(id).map_or([f32::INFINITY; 3], |i| i.position);
        let gate_pos = self.teslas.gates[index].position;
        if distance(gate_pos, position) > SIZE_OF_TRIGGER * 2.2 {
            self.sessions.get_mut(&id).unwrap().channel.console(
                srv,
                conn,
                "red#You are too far from a tesla gate!",
            );
            return;
        }
        let damage = crate::unity_random::stream().int(200, 300) as f32;
        self.deal_damage(srv, id, DamageHandler::new(Kind::Tesla { reason }, damage, Footprint::default()));
    }
}

#[cfg(test)]
mod tests;
