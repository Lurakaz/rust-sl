//! MicroHIDItem: CycleController phases, the three firing modes, energy,
//! damage, the overcharge explosion and the synced databases.
use crate::HashMap;
use super::{firearms::autosync, ItemType, World};
use crate::{
    damage::{DamageHandler, Hitbox, Kind},
    layout::geometry::{ATTACK, DEFAULT_LAYER},
    movement::Melee,
    roles::RoleTypeId as Role,
};
use rapier3d::prelude::Vector;
use sl_core::{ConnId, Identity, Server, RELIABLE};
use sl_mirror::{NetworkReader, NetworkWriter};

/// Subcomponent sync ids in the AllSubcomponents order of the prefab.
pub(super) mod module {
    pub const ENERGY: u8 = 3;
    pub const CYCLE: u8 = 4;
    pub const BACKTRACKER: u8 = 5;
    pub const BROKEN: u8 = 6;
    pub const INPUT: u8 = 7;
    pub const INSPECTOR: u8 = 8;
    pub const WINDUP: u8 = 10;
    pub const MOVEMENT_SPEED: u8 = 11;
}
/// MicroHidPhase.
pub(crate) mod phase {
    pub const STANDBY: u8 = 0;
    pub const WINDING_UP: u8 = 1;
    pub const WINDING_DOWN: u8 = 2;
    pub const WOUND_UP: u8 = 3;
    pub const FIRING: u8 = 4;
}
use phase::*;
/// MicroHidFiringMode.
const PRIMARY: u8 = 0;
const CHARGE: u8 = 1;
const BROKEN: u8 = 2;
/// InputSyncModule.SyncData.
pub(super) const INPUT_PRIMARY: u8 = 1;
pub(super) const INPUT_SECONDARY: u8 = 2;
/// BrokenSyncModule.RpcType.
const BREAK_SPECIFIC: u8 = 0;
const RESYNC_ALL: u8 = 1;
const UNBREAK_SPECIFIC: u8 = 2;
/// DrawAndInspectorModule.RpcType.
const ADD_PICKUP: u8 = 0;
const ON_EQUIPPED: u8 = 1;
const ON_HOLSTERED: u8 = 2;
const INSPECT_REQUESTED: u8 = 3;

/// CycleController.MinIdleCooldown.
const MIN_IDLE_COOLDOWN: f32 = 1.5;
/// BacktrackerModule.BacktrackExpirationSeconds.
const BACKTRACK_EXPIRATION: f64 = 0.5;
/// HitregUtils._hitMarkerSize.
const HITMARKER_SIZE: f32 = 1.5;
/// ChargeFireModeModule constants.
const MAX_SUSTAIN: f32 = 8.;
const START_FIRING_ENERGY: f32 = 0.1;
const EXPLOSION_ENERGY: f32 = 0.25;
const EXPLOSION_DAMAGE: f32 = 125.;
const EXPLOSION_DOOR_DAMAGE: f32 = 350.;
const EXPLOSION_RADIUS: f32 = 10.;
const EXPLOSION_BLACKOUT: f32 = 1.;
const EXPLOSION_FORCE: f32 = 8.;
const SHOES_DISTANCE: f32 = 3.;
/// BypassableLocks: Regular079, Lockdown079, NoPower and Lockdown2176.
const BYPASSABLE_LOCKS: u16 = {
    use crate::layout::doors::lock::*;
    REGULAR_079 | LOCKDOWN_079 | NO_POWER | LOCKDOWN_2176
};
/// BrokenFireModeModule: FiringConeDot and FiringAlwaysIncludeDistSqr.
const CONE_DOT: f32 = 0.866_025_4;
const ALWAYS_INCLUDE_SQR: f32 = 1.;
/// MovementSpeedModule._movementSpeedLimit and MovementPenaltyModule stamina percent.
const SPEED_LIMIT: f32 = 5.4;
const STAMINA_USAGE: f32 = 1.3;
/// AudioController source maxDistance.
const WINDUP_RANGE: f32 = 30.;
const FIRING_RANGE: f32 = 45.;

/// FiringModeControllerModule constants of one mode.
struct Mode {
    wind_up: f32,
    wind_down: f32,
    drain: [f32; 3],
    range: f32,
    thickness: f32,
    damage: f32,
}
const MODES: [Mode; 3] = [
    Mode { wind_up: 1. / 3., wind_down: 1., drain: [0., 0., 0.04], range: 7., thickness: 0.55, damage: 400. },
    Mode { wind_up: 1. / 7., wind_down: 1. / 7., drain: [0.01, 0.015, 0.1], range: 10., thickness: 0.65, damage: 1000. },
    Mode { wind_up: 1. / 3., wind_down: 1., drain: [0., 0., 0.05], range: 4., thickness: 0., damage: 400. },
];

/// CycleSyncModule.SyncedCycleController.
struct Cycle {
    serial: u16,
    phase: u8,
    mode: u8,
    windup: f32,
    idle: f32,
    sent_phase: Option<u8>,
    sent_windup: Option<u8>,
    /// MicroHIDPickup.PickupsBySerial.
    pickup: Option<u32>,
}
impl Cycle {
    fn write(&self, w: &mut NetworkWriter) {
        w.write_u16(self.serial);
        w.write_u8(self.phase);
        if self.phase != STANDBY {
            w.write_u8(self.mode);
        }
    }
}

/// Instance state of the subcomponents while in an inventory.
#[derive(Default)]
struct Held {
    owner: u32,
    input: u8,
    /// ChargeFireModeModule._prevStatus, _woundUpElapsed and _alreadyExploded.
    prev_status: u8,
    wound_up: f32,
    exploded: bool,
    /// EnergyManagerModule._serverLastSentEnergy.
    sent_energy: u8,
    /// BacktrackerModule message and its timestamp.
    backtrack: Option<(f64, Vec<u8>)>,
    dropped: bool,
}

/// MovementSpeedModule.SpeedModifier.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpeedModifier {
    active: bool,
    multiplier: f32,
    limit: f32,
}

/// The static databases, in their insertion order.
#[derive(Default)]
pub(crate) struct MicroHids {
    cycles: Vec<Cycle>,
    energy: Vec<(u16, f32)>,
    broken: Vec<u16>,
    modifiers: Vec<(u16, SpeedModifier)>,
    /// PickupAnimSerials.
    pickup_anims: Vec<u16>,
    held: HashMap<u16, Held>,
    /// The template's own _serverLastSentEnergy.
    template_energy: u8,
}
impl MicroHids {
    fn cycle(&mut self, serial: u16) -> &mut Cycle {
        let i = match self.cycles.iter().position(|c| c.serial == serial) {
            Some(i) => i,
            None => {
                self.cycles.push(Cycle {
                    serial,
                    phase: STANDBY,
                    mode: PRIMARY,
                    windup: 0.,
                    idle: 0.,
                    sent_phase: None,
                    sent_windup: None,
                    pickup: None,
                });
                self.cycles.len() - 1
            }
        };
        &mut self.cycles[i]
    }
    pub(crate) fn energy(&self, serial: u16) -> f32 {
        self.energy.iter().find(|e| e.0 == serial).map_or(1., |e| e.1)
    }
    fn modifier(&self, serial: u16) -> SpeedModifier {
        self.modifiers.iter().find(|m| m.0 == serial).map_or(
            SpeedModifier { active: true, multiplier: 1., limit: SPEED_LIMIT },
            |m| m.1,
        )
    }
    /// IStaminaModifier usage, IMovementSpeedModifier multiplier and limit of the held item.
    pub(super) fn held_modifiers(&self, serial: u16) -> Option<(f32, f32, f32)> {
        self.held.contains_key(&serial).then(|| {
            let m = self.modifier(serial);
            if m.active {
                (STAMINA_USAGE, m.multiplier, m.limit)
            } else {
                (STAMINA_USAGE, 1., f32::MAX)
            }
        })
    }
}

impl World {
    pub(crate) fn micro_broken(&self, serial: u16) -> bool {
        self.inventory.micro_hids.broken.contains(&serial)
    }
    pub(crate) fn micro_windup(&self, serial: u16) -> f32 {
        self.micro_cycle(serial).map_or(0., |c| c.windup)
    }
    /// The CycleController phase and WindupSyncModule.GetProgress.
    pub(crate) fn micro_display(&self, serial: u16) -> (u8, f32) {
        self.micro_cycle(serial).map_or((phase::STANDBY, 0.), |c| (c.phase, c.windup))
    }
    fn micro_cycle(&self, serial: u16) -> Option<&Cycle> {
        self.inventory.micro_hids.cycles.iter().find(|c| c.serial == serial)
    }

    #[cfg(test)]
    pub(crate) fn set_micro_windup(&mut self, serial: u16, windup: f32) {
        self.inventory.micro_hids.cycle(serial).windup = windup;
    }

    /// IllPassThanksHandler.CheckConditionsForVictim.
    pub(crate) fn micro_busy(&self, id: u32) -> bool {
        let phase = self.micro_cycle(self.held_serial(id)).map(|c| c.phase);
        matches!(phase, Some(WINDING_UP | FIRING))
    }

    /// AudioController.TryGetSoundEmissionRange.
    pub(super) fn micro_sound_range(&self, serial: u16) -> f32 {
        match self.micro_cycle(serial).map(|c| c.phase) {
            Some(WINDING_UP | WINDING_DOWN | WOUND_UP) => WINDUP_RANGE,
            Some(FIRING) => FIRING_RANGE,
            _ => 0.,
        }
    }

    fn micro_rpc(&self, srv: &mut Server, header: u16, module: u8, data: &[u8]) {
        let w = autosync(header, ItemType::MicroHID, module, data);
        self.send_to_ready(srv, w.as_slice());
    }

    /// EnergyManagerModule.ServerSetEnergy; a zero `header` is the item template.
    pub(crate) fn micro_set_energy(&mut self, srv: &mut Server, header: u16, serial: u16, amount: f32) {
        let amount = amount.clamp(0., 1.);
        let hids = &mut self.inventory.micro_hids;
        match hids.energy.iter_mut().find(|e| e.0 == serial) {
            Some(e) => e.1 = amount,
            None => hids.energy.push((serial, amount)),
        }
        let encoded = (amount * 255.) as u8;
        let sent = match hids.held.get_mut(&header) {
            Some(held) => &mut held.sent_energy,
            None => &mut hids.template_energy,
        };
        if *sent != encoded {
            *sent = encoded;
            self.send_micro_energy(srv, header, serial, encoded);
        }
    }
    fn send_micro_energy(&self, srv: &mut Server, header: u16, serial: u16, encoded: u8) {
        let [lo, hi] = serial.to_le_bytes();
        self.micro_rpc(srv, header, module::ENERGY, &[lo, hi, encoded]);
    }

    /// BrokenSyncModule.ServerSetBroken; a zero `header` is the item template.
    pub(crate) fn micro_set_broken(&mut self, srv: &mut Server, header: u16, serial: u16, broken: bool) {
        let list = &mut self.inventory.micro_hids.broken;
        if broken && !list.contains(&serial) {
            list.push(serial);
        } else if !broken {
            list.retain(|&s| s != serial);
        }
        let [lo, hi] = serial.to_le_bytes();
        let kind = if broken { BREAK_SPECIFIC } else { UNBREAK_SPECIFIC };
        self.micro_rpc(srv, header, module::BROKEN, &[kind, lo, hi]);
    }

    /// DrawAndInspectorModule.ServerRegisterSerial.
    pub(super) fn micro_register_pickup(&mut self, srv: &mut Server, serial: u16) {
        self.inventory.micro_hids.pickup_anims.push(serial);
        let [lo, hi] = serial.to_le_bytes();
        self.micro_rpc(srv, 0, module::INSPECTOR, &[ADD_PICKUP, lo, hi]);
    }

    /// MicroHIDPickup.Start.
    pub(super) fn micro_pickup_spawned(&mut self, net: u32) {
        if let Some(serial) = self.pickup(net).map(|p| p.info.serial) {
            self.inventory.micro_hids.cycle(serial).pickup = Some(net);
        }
    }
    /// MicroHIDPickup.OnDestroy.
    pub(super) fn micro_pickup_destroyed(&mut self, net: u32) {
        for cycle in &mut self.inventory.micro_hids.cycles {
            if cycle.pickup == Some(net) {
                cycle.pickup = None;
            }
        }
    }

    /// ModularAutosyncItem.OnAdded.
    pub(super) fn micro_added(&mut self, srv: &mut Server, id: u32, serial: u16) {
        let hids = &mut self.inventory.micro_hids;
        hids.cycle(serial);
        hids.held.insert(serial, Held { owner: id, ..Default::default() });
        let encoded = (hids.energy(serial) * 255.) as u8;
        self.send_micro_energy(srv, serial, serial, encoded);
        if self.micro_broken(serial) {
            self.micro_set_broken(srv, serial, serial, true);
        }
    }
    /// The pickup of ItemBase.OnRemoved(pickup).
    pub(super) fn micro_dropped(&mut self, serial: u16) {
        if let Some(held) = self.inventory.micro_hids.held.get_mut(&serial) {
            held.dropped = true;
        }
    }
    /// ModularAutosyncItem.OnRemoved.
    pub(super) fn micro_removed(&mut self, srv: &mut Server, serial: u16) {
        if self.inventory.micro_hids.held.remove(&serial).is_some_and(|h| !h.dropped) {
            self.micro_clear_modifier(srv, serial);
        }
    }
    pub(super) fn micro_equipped(&mut self, srv: &mut Server, serial: u16) {
        self.micro_rpc(srv, serial, module::INSPECTOR, &[ON_EQUIPPED]);
    }
    pub(super) fn micro_holstered(&mut self, srv: &mut Server, serial: u16) {
        let hids = &mut self.inventory.micro_hids;
        hids.pickup_anims.retain(|&s| s != serial);
        if let Some(held) = hids.held.get_mut(&serial) {
            held.input = 0;
        }
        self.micro_rpc(srv, serial, module::INSPECTOR, &[ON_HOLSTERED]);
    }

    /// MicroHIDItem.AllowHolster.
    pub(super) fn micro_allow_holster(&self, serial: u16) -> bool {
        self.micro_cycle(serial).is_none_or(|c| c.phase == STANDBY)
    }

    /// ModularAutosyncItem.ServerProcessCmd of the held item.
    pub(super) fn micro_command(&mut self, srv: &mut Server, id: u32, serial: u16, payload: &[u8]) {
        let Some((&index, data)) = payload.split_first() else {
            return;
        };
        if self.held_serial(id) != serial {
            return;
        }
        let now = srv.local_time();
        let usage_blocked = self.has_block(id, crate::blockers::blocked::ITEM_USAGE);
        let Some(held) = self.inventory.micro_hids.held.get_mut(&serial) else {
            return;
        };
        match index {
            module::INPUT => held.input = data.first().copied().unwrap_or(held.input),
            module::BACKTRACKER => held.backtrack = Some((now, data.to_vec())),
            module::INSPECTOR if !usage_blocked && self.may_inspect(srv, id, serial) => {
                self.micro_rpc(srv, serial, module::INSPECTOR, &[INSPECT_REQUESTED]);
            }
            _ => {}
        }
    }

    fn micro_clear_modifier(&mut self, srv: &mut Server, serial: u16) {
        self.inventory.micro_hids.modifiers.retain(|m| m.0 != serial);
        let [lo, hi] = serial.to_le_bytes();
        self.micro_rpc(srv, serial, module::MOVEMENT_SPEED, &[lo, hi, 1]);
    }

    /// MicroHIDMovementEffectCommand.Execute.
    pub(crate) fn micro_movement_command(&mut self, srv: &mut Server, args: &[&str]) -> Result<String, String> {
        let title = |b: bool| if b { "True" } else { "False" };
        let Some(serial) = args.first() else {
            let mut out = String::from("Showing the list:");
            for (serial, m) in &self.inventory.micro_hids.modifiers {
                out += &format!("\n{serial} = {} {} {}", title(m.active), m.multiplier, m.limit);
            }
            return Ok(out);
        };
        let Some(action) = args.get(1) else {
            return Err("You did not provide sufficient arguments! micromovementeffect serial clear / isActive (bool) multiplier (float) (optional) limit (float) (optional)".into());
        };
        let bad = || "Input string was not in a correct format.".to_string();
        let serial: u16 = serial.parse().map_err(|_| bad())?;
        if !self.inventory.micro_hids.held.contains_key(&serial) {
            return Ok("Serial does not exists!".into());
        }
        if *action == "clear" {
            self.micro_clear_modifier(srv, serial);
            return Ok("Done!".into());
        }
        let active = action.trim().to_ascii_lowercase().parse().map_err(|_| bad())?;
        let float = |i: usize, default: f32| args.get(i).map_or(Ok(default), |v| v.parse::<f32>().map_err(|_| bad()));
        let modifier = SpeedModifier { active, multiplier: float(2, 1.)?, limit: float(3, SPEED_LIMIT)? };
        if modifier.multiplier.is_finite() && modifier.limit.is_finite() {
            let modifiers = &mut self.inventory.micro_hids.modifiers;
            match modifiers.iter_mut().find(|m| m.0 == serial) {
                Some(m) => m.1 = modifier,
                None => modifiers.push((serial, modifier)),
            }
            let mut w = NetworkWriter::with_capacity(12);
            write_modifier(&mut w, serial, modifier);
            self.micro_rpc(srv, serial, module::MOVEMENT_SPEED, w.as_slice());
        }
        Ok("Done!".into())
    }

    /// The subcomponents' ServerOnPlayerConnected.
    pub(crate) fn send_micro_hids(&self, srv: &mut Server, conn: ConnId) {
        let hids = &self.inventory.micro_hids;
        let mut energy = NetworkWriter::new();
        for &(serial, value) in &hids.energy {
            energy.write_u16(serial);
            energy.write_u8((value * 255.) as u8);
        }
        let mut cycles = NetworkWriter::new();
        for cycle in hids.cycles.iter().filter(|c| c.phase != STANDBY) {
            cycle.write(&mut cycles);
        }
        let mut broken = NetworkWriter::new();
        broken.write_u8(RESYNC_ALL);
        let mut anims = NetworkWriter::new();
        anims.write_u8(ADD_PICKUP);
        for (w, list) in [(&mut broken, &hids.broken), (&mut anims, &hids.pickup_anims)] {
            for &serial in list {
                w.write_u16(serial);
            }
        }
        let mut speed = NetworkWriter::new();
        for &(serial, m) in &hids.modifiers {
            write_modifier(&mut speed, serial, m);
        }
        for (index, w) in [
            (module::ENERGY, energy),
            (module::CYCLE, cycles),
            (module::BROKEN, broken),
            (module::INSPECTOR, anims),
            (module::MOVEMENT_SPEED, speed),
        ] {
            srv.send_bytes(conn, autosync(0, ItemType::MicroHID, index, w.as_slice()).as_slice(), RELIABLE);
        }
    }

    /// CycleSyncModule.Update and MicroHIDPickup.Update, then the energy of
    /// EquipUpdate and the TemplateUpdate syncs.
    pub(super) fn update_micro_hids(&mut self, srv: &mut Server, dt: f32) {
        for i in 0..self.inventory.micro_hids.cycles.len() {
            let serial = self.inventory.micro_hids.cycles[i].serial;
            let owner = self.inventory.micro_hids.held.get(&serial).map(|h| h.owner);
            if owner.is_some() || self.inventory.micro_hids.cycles[i].pickup.is_some() {
                self.update_micro_phase(srv, i, owner, dt);
            }
            if let Some(owner) = owner {
                if self.held_serial(owner) == serial {
                    self.drain_micro(srv, i, dt);
                }
            }
        }
        if self.inventory.micro_hids.cycles.iter().any(|c| c.sent_phase != Some(c.phase)) {
            let mut w = NetworkWriter::new();
            for cycle in &mut self.inventory.micro_hids.cycles {
                if cycle.sent_phase != Some(cycle.phase) {
                    cycle.write(&mut w);
                    cycle.sent_phase = Some(cycle.phase);
                }
            }
            self.micro_rpc(srv, 0, module::CYCLE, w.as_slice());
        }
        // WindupSyncModule.TemplateUpdate.
        for i in 0..self.inventory.micro_hids.cycles.len() {
            let cycle = &mut self.inventory.micro_hids.cycles[i];
            let encoded = (cycle.windup * 255.).round_ties_even() as u8;
            if cycle.sent_windup != Some(encoded) {
                cycle.sent_windup = Some(encoded);
                let serial = cycle.serial;
                self.micro_rpc(srv, serial, module::WINDUP, &[encoded]);
            }
        }
    }

    /// EnergyManagerModule.EquipUpdate.
    fn drain_micro(&mut self, srv: &mut Server, i: usize, dt: f32) {
        let cycle = &self.inventory.micro_hids.cycles[i];
        let drain = &MODES[usize::from(cycle.mode)].drain;
        let rate = match cycle.phase {
            STANDBY => return,
            WINDING_UP => drain[0],
            WOUND_UP => drain[1],
            FIRING => drain[2],
            _ => 0.,
        };
        let serial = cycle.serial;
        let energy = self.inventory.micro_hids.energy(serial) - rate * dt;
        self.micro_set_energy(srv, serial, serial, energy);
    }

    /// (Primary, Secondary) of InputSyncModule.
    fn micro_input(&self, serial: u16) -> (bool, bool) {
        self.inventory.micro_hids.held.get(&serial).map_or((false, false), |h| {
            if h.input == 0 || self.has_block(h.owner, crate::blockers::blocked::ITEM_PRIMARY_ACTION) {
                (false, false)
            } else {
                (h.input & INPUT_PRIMARY != 0, h.input & INPUT_SECONDARY != 0)
            }
        })
    }

    /// FiringModeControllerModule.ValidateUpdate.
    fn micro_validate(&self, serial: u16, mode: u8) -> bool {
        let (primary, secondary) = self.micro_input(serial);
        let energy = self.inventory.micro_hids.energy(serial) > 0.;
        match mode {
            CHARGE => (primary || secondary) && energy && !self.micro_broken(serial),
            _ => primary && energy,
        }
    }

    /// CycleController.UpdatePhase.
    fn update_micro_phase(&mut self, srv: &mut Server, i: usize, owner: Option<u32>, dt: f32) {
        let Cycle { serial, phase, mode, windup, .. } = self.inventory.micro_hids.cycles[i];
        let rates = &MODES[usize::from(mode)];
        let valid = || owner.is_some() && self.micro_validate(serial, mode);
        // ValidateEnterFire is the primary input in every mode.
        let next = match phase {
            STANDBY => {
                let cycle = &mut self.inventory.micro_hids.cycles[i];
                if cycle.idle < MIN_IDLE_COOLDOWN {
                    cycle.idle += dt;
                    return;
                }
                if owner.is_none() {
                    return;
                }
                let (primary, secondary) = self.micro_input(serial);
                let broken = self.micro_broken(serial);
                let started = [(PRIMARY, primary && !broken), (CHARGE, secondary && !broken), (BROKEN, primary && broken)]
                    .into_iter()
                    .find(|&(mode, start)| start && self.micro_validate(serial, mode));
                if let Some((mode, _)) = started {
                    let cycle = &mut self.inventory.micro_hids.cycles[i];
                    cycle.idle = 0.;
                    cycle.mode = mode;
                    self.set_micro_phase(srv, i, WINDING_UP);
                }
                return;
            }
            WINDING_UP => {
                let windup = (windup + rates.wind_up * dt).clamp(0., 1.);
                let next = if !valid() {
                    WINDING_DOWN
                } else if windup >= 1. {
                    if self.micro_input(serial).0 { FIRING } else { WOUND_UP }
                } else {
                    WINDING_UP
                };
                self.inventory.micro_hids.cycles[i].windup = windup;
                next
            }
            WINDING_DOWN => {
                let windup = (windup - rates.wind_down * dt).clamp(0., 1.);
                self.inventory.micro_hids.cycles[i].windup = windup;
                if windup <= 0. { STANDBY } else { WINDING_DOWN }
            }
            _ if !valid() => WINDING_DOWN,
            WOUND_UP if self.micro_input(serial).0 => FIRING,
            same => same,
        };
        self.set_micro_phase(srv, i, next);
        if let Some(owner) = owner {
            self.update_micro_mode(srv, owner, serial, mode, next, dt);
        }
    }

    fn set_micro_phase(&mut self, srv: &mut Server, i: usize, phase: u8) {
        let cycle = &mut self.inventory.micro_hids.cycles[i];
        if cycle.phase == phase {
            return;
        }
        cycle.phase = phase;
        let serial = cycle.serial;
        if phase == WINDING_DOWN {
            self.hid_winding_down(srv, serial);
        }
    }

    /// FiringModeControllerModule.ServerUpdateSelected.
    fn update_micro_mode(&mut self, srv: &mut Server, owner: u32, serial: u16, mode: u8, status: u8, dt: f32) {
        if mode == CHARGE {
            let Some(held) = self.inventory.micro_hids.held.get_mut(&serial) else {
                return;
            };
            if status != held.prev_status {
                held.prev_status = status;
                if status == WOUND_UP {
                    held.wound_up = 0.;
                } else if status == FIRING {
                    let energy = self.inventory.micro_hids.energy(serial) - START_FIRING_ENERGY;
                    self.micro_set_energy(srv, serial, serial, energy);
                }
            }
            if status == WOUND_UP {
                let held = self.inventory.micro_hids.held.get_mut(&serial).unwrap();
                held.wound_up += dt;
                if held.wound_up >= MAX_SUSTAIN {
                    self.micro_explode(srv, owner, serial);
                }
                return;
            }
        }
        if status == FIRING {
            self.micro_fire(srv, owner, serial, mode, dt);
        }
    }

    /// BacktrackerModule.BacktrackAll: the claimed poses, or the current ones
    /// when the last message expired.
    fn micro_backtrack(&self, srv: &Server, owner: u32, serial: u16) -> Option<Melee> {
        let message = self.inventory.micro_hids.held.get(&serial).and_then(|h| h.backtrack.as_ref());
        if let Some((time, data)) = message {
            if srv.local_time() - time <= BACKTRACK_EXPIRATION {
                let mut r = NetworkReader::new(data);
                if let Ok(waypoint) = r.read_u8() {
                    if let Some(mut melee) = self.read_melee(srv, owner, &mut r, waypoint, false) {
                        // WaypointBase.GetWorldspaceRotation.
                        melee.rotation = self.layout.anchor_rotation(waypoint) * melee.rotation;
                        return Some(melee);
                    }
                }
            }
        }
        let (camera, rotation) = self.camera_pose(srv, owner)?;
        Some(Melee::from_pose(camera, rotation))
    }

    /// The three ServerFire methods.
    fn micro_fire(&mut self, srv: &mut Server, owner: u32, serial: u16, mode: u8, dt: f32) {
        let Some(melee) = self.micro_backtrack(srv, owner, serial) else {
            return;
        };
        let Some(feet) = melee.center(srv, owner) else {
            return;
        };
        let settings = &MODES[usize::from(mode)];
        let forward = melee.rotation * Vector::z();
        let mut targets: Vec<(u32, f32, Hitbox)> = Vec::new();
        for target in self.hub_ids() {
            let Some(center) = melee.center(srv, target).filter(|_| target != owner) else {
                continue;
            };
            let Some(boxes) = self.hitboxes(target, center) else {
                continue;
            };
            let (origin, hits) = if mode == BROKEN {
                // HitregUtils.OverlapSphere and CheckAngle.
                let mut hits = boxes.overlap_sphere(feet, settings.range);
                hits.retain(|&i| {
                    let aim = boxes.center(i) - melee.camera;
                    aim.norm_squared() < ALWAYS_INCLUDE_SQR || aim.normalize().dot(&forward) >= CONE_DOT
                });
                (feet, hits)
            } else {
                // HitregUtils.Raycast.
                let hits = boxes.sphere_cast(melee.camera, forward, settings.thickness, settings.range);
                (melee.camera, hits.into_iter().map(|(_, i)| i).collect())
            };
            let hit = hits
                .into_iter()
                .find(|&i| !self.layout.scene.obstructed(origin.into(), boxes.center(i).into(), ATTACK));
            if let Some(i) = hit {
                targets.push((target, (center - feet).norm_squared(), boxes.kind(i)));
            }
        }
        // Every detected BreakableGlass is damaged, whatever the firing mode.
        let scene = &self.layout.scene;
        let mut panes: Vec<_> = if mode == BROKEN {
            let mut panes = scene.glass_in_sphere(feet, settings.range);
            // Unlike Raycast, OverlapSphere does not exempt the pane itself
            // from its line of sight.
            panes.retain(|p| {
                let aim = p.center - melee.camera;
                (aim.norm_squared() < ALWAYS_INCLUDE_SQR || aim.normalize().dot(&forward) >= CONE_DOT)
                    && !scene.obstructed(feet.into(), p.center.into(), ATTACK)
            });
            panes
        } else {
            let hits = scene.sphere_cast_glass(melee.camera, forward, settings.thickness, settings.range);
            let panes = hits.into_iter().map(|(_, p)| p);
            panes.filter(|p| scene.pane_visible(melee.camera, p)).collect()
        };
        panes.dedup_by_key(|p| p.window);
        if !panes.is_empty() {
            let attacker = self.footprint(owner);
            for pane in panes {
                if self.damage_window(srv, pane.window, settings.damage * dt, Some(&attacker)) {
                    self.sized_hitmarker(srv, owner, HITMARKER_SIZE, true);
                }
            }
        }
        if mode == PRIMARY {
            // PrimaryFireModeModule only damages the closest player.
            let closest = targets.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1));
            targets.clear();
            targets.extend(closest);
        }
        for (target, _, hitbox) in targets {
            // HitregUtils.ServerDealDamage.
            let mut h = DamageHandler::new(
                Kind::MicroHid { mode, prevent_ragdoll: false },
                settings.damage * dt,
                self.footprint(owner),
            );
            h.hitbox = hitbox;
            if self.deal_damage(srv, target, h.clone()) && self.hitmarker_allowed(&h, target) {
                self.sized_hitmarker(srv, owner, HITMARKER_SIZE, true);
            }
        }
        if mode == CHARGE {
            self.micro_open_doors(melee.camera, forward, settings);
        }
    }

    /// ChargeFireModeModule.HandlePotentialDoor for every button in the cast.
    fn micro_open_doors(&mut self, camera: Vector<f32>, forward: Vector<f32>, settings: &Mode) {
        for door in 0..self.doors.list.len() {
            let d = &self.doors.list[door];
            if d.kind != crate::layout::doors::Kind::Breakable || d.vars.target || d.vars.locks & !BYPASSABLE_LOCKS != 0 {
                continue;
            }
            let hit = d.buttons().any(|point| {
                let delta = Vector::from(point) - camera;
                let along = delta.dot(&forward).clamp(0., settings.range);
                (delta - forward * along).norm() <= settings.thickness
                    && !self.layout.scene.obstructed(camera.into(), short_of(camera, point.into()), ATTACK)
            });
            if hit && self.doors.allow_interacting(door) {
                self.door_set_target(door, true);
            }
        }
    }

    /// ChargeFireModeModule.ServerExplode.
    fn micro_explode(&mut self, srv: &mut Server, owner: u32, serial: u16) {
        let Some(held) = self.inventory.micro_hids.held.get_mut(&serial) else {
            return;
        };
        if std::mem::replace(&mut held.exploded, true) {
            return;
        }
        self.micro_set_broken(srv, serial, serial, true);
        let Some(position) = srv.identity(owner).map(|i| i.position).filter(|_| self.hub_body(owner).is_some()) else {
            return;
        };
        let energy = self.inventory.micro_hids.energy(serial) - EXPLOSION_ENERGY;
        self.micro_set_energy(srv, serial, serial, energy);
        for door in self.doors_in_sphere(position, EXPLOSION_RADIUS) {
            // CheckIntercolLineOfSight for any button of the door.
            let visible = self.doors.list[door].buttons().any(|point| {
                let end = short_of(position.into(), point.into());
                !self.layout.scene.obstructed(position, end, ATTACK)
            });
            if visible {
                self.damage_door(srv, door, EXPLOSION_DOOR_DAMAGE, crate::layout::doors::damage::GRENADE, Some(owner));
            }
        }
        let Some(room) = self.layout.room_at(position) else {
            return;
        };
        self.overcharge_lights(room, EXPLOSION_BLACKOUT);
        let ground = self
            .layout
            .scene
            .sphere_cast(position, 0., Vector::y() * -SHOES_DISTANCE, DEFAULT_LAYER as u32);
        if let Some(hit) = ground {
            let Some(asset) = self.current_role(owner).and_then(|r| shoes(r.role)) else {
                return;
            };
            let yaw = self.camera_pose(srv, owner).map_or(0., |(_, r)| {
                let f = r * Vector::z();
                f.x.atan2(f.z)
            });
            // Quaternion.Euler(CurrentHorizontal * up + normal), in degrees.
            let n = hit.normal.map(f32::to_radians);
            use rapier3d::na::UnitQuaternion;
            let rotation = UnitQuaternion::from_axis_angle(&Vector::y_axis(), yaw + n.y)
                * UnitQuaternion::from_axis_angle(&Vector::x_axis(), n.x)
                * UnitQuaternion::from_axis_angle(&Vector::z_axis(), n.z);
            let mut at = position;
            at[1] -= hit.distance;
            // The shoes only carry a TransformWaypointFollower.
            self.layout.pending = Some(Vec::new());
            let identity = Identity::new(asset, 0, Vec::new())
                .with_transform(at, super::pickups::components(&rotation))
                .named("Shoes(Clone)");
            srv.spawn(identity, None, self);
        }
        // ExplodePlayer.
        let serials: Vec<u16> =
            self.inventory(owner).map_or_else(Vec::new, |inv| inv.items.iter().map(|(serial, _)| serial).collect());
        for serial in serials {
            let Some(net) = self.server_drop_item(srv, owner, serial) else {
                continue;
            };
            if let Some(body) = self.inventory.pickups.bodies.get_mut(&net) {
                // AddExplosionForce at the owner with an 8 m upwards modifier.
                body.velocity.y += EXPLOSION_FORCE;
                body.wake();
            }
        }
        self.spawn_explosion_effect(srv, position.into(), ItemType::GrenadeHE);
        let h = DamageHandler::new(
            Kind::MicroHid { mode: PRIMARY, prevent_ragdoll: true },
            EXPLOSION_DAMAGE,
            self.footprint(owner),
        );
        self.deal_damage(srv, owner, h);
    }
}

/// A linecast end just short of a button, which may hit its own collider.
fn short_of(from: Vector<f32>, to: Vector<f32>) -> [f32; 3] {
    let delta = to - from;
    let distance = delta.norm();
    (from + delta * ((distance - 0.2).max(0.) / distance.max(1e-4))).into()
}

/// ChargeFireModeModule._explosionBoots: ClassD, Scientist, Guard, MTF and Chaos shoes.
fn shoes(role: Role) -> Option<u32> {
    Some(match role {
        Role::ClassD => 1654545931,
        Role::Scientist => 1030036853,
        Role::FacilityGuard => 1953250745,
        Role::NtfSpecialist | Role::NtfSergeant | Role::NtfCaptain | Role::NtfPrivate | Role::Tutorial => 564970011,
        Role::ChaosConscript | Role::ChaosRifleman | Role::ChaosMarauder | Role::ChaosRepressor => 2527986335,
        _ => return None,
    })
}

fn write_modifier(w: &mut NetworkWriter, serial: u16, m: SpeedModifier) {
    w.write_u16(serial);
    w.write_bool(false);
    w.write_bool(m.active);
    w.write_f32(m.multiplier);
    w.write_f32(m.limit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Lobby;

    const DT: f32 = 0.02;

    async fn holding(players: usize) -> (Lobby, u32, u16) {
        let mut l = Lobby::new(players, Default::default()).await;
        let ids = l.players.clone();
        for &id in &ids {
            l.set_role(id, Role::ClassD);
            l.world.server_set_effect(id, super::super::effects::index::SPAWN_PROTECTED, 0);
        }
        let a = ids[0];
        let serial = l.world.server_add_item(&mut l.server, a, ItemType::MicroHID).unwrap();
        l.world.server_select_item(&mut l.server, a, serial);
        (l, a, serial)
    }
    fn input(l: &mut Lobby, id: u32, serial: u16, bits: u8) {
        l.world.process_autosync(&mut l.server, id, serial, ItemType::MicroHID as u8, &[module::INPUT, bits]);
    }
    fn run(l: &mut Lobby, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            l.world.update_micro_hids(&mut l.server, DT);
        }
    }
    fn phase(l: &Lobby, serial: u16) -> u8 {
        l.world.micro_cycle(serial).unwrap().phase
    }
    /// Places a human SCP target in front of the shooter.
    fn aim(l: &mut Lobby, a: u32, b: u32, distance: f32) {
        l.set_role(b, Role::Scp049);
        l.world.server_set_effect(b, super::super::effects::index::SPAWN_PROTECTED, 0);
        let (camera, rotation) = l.world.camera_pose(&l.server, a).unwrap();
        let feet = l.server.identity(a).unwrap().position;
        let mut at = camera + rotation * Vector::z() * distance;
        at.y = feet[1];
        l.server.identity_mut(b).unwrap().position = at.into();
    }

    #[tokio::test]
    async fn firing_modes_damage_glass_in_reach() {
        for mode in [PRIMARY, CHARGE, BROKEN] {
            let (mut l, a, serial) = holding(1).await;
            l.world.generate_layout(&mut l.server, 1);
            let (window, from, dir) = l.world.exposed_window();
            let health = l.world.window_health(window);
            l.look_along(a, from, dir);
            l.drain();
            l.world.micro_fire(&mut l.server, a, serial, mode, 0.001);
            // HitregUtils.OverlapSphere rejects any Linecast hit, so the pane's
            // own surface shields a pivot inside its box from the broken mode.
            if mode == BROKEN {
                assert_eq!(l.world.window_health(window), health);
                continue;
            }
            let damage = MODES[usize::from(mode)].damage * 0.001;
            assert!((health - l.world.window_health(window) - damage).abs() < 1e-3, "{mode}");
            assert!(!l.outgoing(a, "Hitmarker+HitmarkerMessage").is_empty());
        }
    }

    #[tokio::test]
    async fn primary_fire_winds_up_drains_and_blocks_holstering() {
        let (mut l, a, serial) = holding(2).await;
        let b = l.players[1];
        aim(&mut l, a, b, 3.);
        run(&mut l, 1.6);
        assert_eq!(phase(&l, serial), STANDBY);
        input(&mut l, a, serial, INPUT_PRIMARY);
        run(&mut l, 1.);
        assert_eq!(phase(&l, serial), WINDING_UP);
        assert!((l.world.micro_windup(serial) - 1. / 3.).abs() < 0.02);
        assert_eq!(l.world.micro_sound_range(serial), WINDUP_RANGE);
        l.world.server_select_item(&mut l.server, a, 0);
        assert_eq!(l.world.held_serial(a), serial, "AllowHolster");
        let health = |l: &Lobby| {
            let s = l.world.stats(b).unwrap();
            s.cur(crate::stats::StatId::Health) + s.cur(crate::stats::StatId::HumeShield)
        };
        let before = health(&l);
        assert_eq!(l.world.inventory.micro_hids.energy(serial), 1.);
        run(&mut l, 3.);
        assert_eq!(phase(&l, serial), FIRING);
        // About one second at 400 damage and 0.04 energy per second.
        let dealt = before - health(&l);
        assert!((350. ..=420.).contains(&dealt), "{dealt}");
        assert!((l.world.inventory.micro_hids.energy(serial) - 0.96).abs() < 0.005);
        input(&mut l, a, serial, 0);
        run(&mut l, 0.5);
        assert_eq!(phase(&l, serial), WINDING_DOWN);
        run(&mut l, 0.7);
        assert_eq!(phase(&l, serial), STANDBY);
        l.world.server_select_item(&mut l.server, a, 0);
        assert_eq!(l.world.held_serial(a), 0);
    }

    #[tokio::test]
    async fn an_overcharged_micro_breaks_and_scatters_the_inventory() {
        let (mut l, a, serial) = holding(1).await;
        l.world.generate_layout(&mut l.server, 1);
        l.set_role(a, Role::ClassD);
        l.world.server_set_effect(a, super::super::effects::index::SPAWN_PROTECTED, 0);
        let serial = {
            l.world.server_remove_item(&mut l.server, a, serial);
            l.world.server_add_item(&mut l.server, a, ItemType::MicroHID).unwrap()
        };
        l.world.server_select_item(&mut l.server, a, serial);
        run(&mut l, 1.6);
        input(&mut l, a, serial, INPUT_SECONDARY);
        run(&mut l, 7.1);
        assert_eq!(phase(&l, serial), WOUND_UP);
        run(&mut l, 7.8);
        assert!(!l.world.micro_broken(serial));
        run(&mut l, 0.4);
        assert!(l.world.micro_broken(serial));
        assert_eq!(l.world.inventory(a).map_or(0, |i| i.items.len()), 0);
        assert!(!l.world.current_role(a).is_some_and(|r| r.role.is_alive()), "125 damage kills a Class-D");
        // The pickup keeps winding down without an owner.
        assert_eq!(phase(&l, serial), WINDING_DOWN);
        run(&mut l, 7.2);
        assert_eq!(phase(&l, serial), STANDBY);
        // 7 s at 0.01, 8 s at 0.015 and the explosion penalty.
        let energy = l.world.inventory.micro_hids.energy(serial);
        assert!((energy - (1. - 0.07 - 0.12 - 0.25)).abs() < 0.01, "{energy}");
    }

    #[tokio::test]
    async fn a_broken_micro_fires_in_a_short_cone() {
        let (mut l, a, serial) = holding(2).await;
        let b = l.players[1];
        l.world.micro_set_broken(&mut l.server, serial, serial, true);
        run(&mut l, 1.6);
        input(&mut l, a, serial, INPUT_PRIMARY | INPUT_SECONDARY);
        run(&mut l, 3.2);
        assert_eq!((phase(&l, serial), l.world.micro_cycle(serial).unwrap().mode), (FIRING, BROKEN));
        for (distance, hit) in [(6., false), (3., true), (-3., false)] {
            aim(&mut l, a, b, distance);
            let shield = l.world.stats(b).unwrap().cur(crate::stats::StatId::HumeShield);
            run(&mut l, 0.1);
            let after = l.world.stats(b).unwrap().cur(crate::stats::StatId::HumeShield);
            assert_eq!(after < shield, hit, "{distance}");
        }
    }

    /// Autosync messages without their Mirror id.
    fn synced(l: &mut Lobby, id: u32) -> Vec<Vec<u8>> {
        l.outgoing(id, super::super::AUTOSYNC).into_iter().map(|m| m[2..].to_vec()).collect()
    }

    #[tokio::test]
    async fn sync_messages_follow_the_module_layout() {
        let (mut l, a, serial) = holding(1).await;
        l.drain();
        let [lo, hi] = serial.to_le_bytes();
        run(&mut l, 1.6);
        input(&mut l, a, serial, INPUT_PRIMARY);
        l.world.update_micro_hids(&mut l.server, DT);
        let kind = ItemType::MicroHID as u8;
        let sent = synced(&mut l, a);
        // Item identifier, payload size, SyncId, then the module data.
        assert!(sent.contains(&vec![0, 0, kind, 5, module::CYCLE, lo, hi, WINDING_UP, PRIMARY]), "{sent:?}");
        run(&mut l, 0.1);
        let sent = synced(&mut l, a);
        assert!(sent.iter().any(|m| m[..5] == [lo, hi, kind, 2, module::WINDUP]), "{sent:?}");
        l.world.process_autosync(&mut l.server, a, serial, kind, &[module::INSPECTOR]);
        let sent = synced(&mut l, a);
        assert!(sent.contains(&vec![lo, hi, kind, 2, module::INSPECTOR, INSPECT_REQUESTED]));
        let text = serial.to_string();
        assert_eq!(l.world.micro_movement_command(&mut l.server, &[&text, "True", "0.5", "3"]).unwrap(), "Done!");
        assert_eq!(l.world.inventory.micro_hids.held_modifiers(serial), Some((1.3, 0.5, 3.)));
        assert!(l.world.micro_movement_command(&mut l.server, &[]).unwrap().ends_with("= True 0.5 3"));
        l.world.micro_movement_command(&mut l.server, &[&text, "clear"]).unwrap();
        assert_eq!(l.world.inventory.micro_hids.held_modifiers(serial), Some((1.3, 1., 5.4)));
    }
}
