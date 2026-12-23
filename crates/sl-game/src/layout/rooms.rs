//! RoomIDListCommand and RoomTPCommand.
use super::{doors::Kind, room_coords, World};
use sl_core::Server;
use std::fmt::Write;

pub(super) const ROOMS: &[&str] = &[
    "Unnamed",
    "LczClassDSpawn",
    "LczComputerRoom",
    "LczCheckpointA",
    "LczCheckpointB",
    "LczToilets",
    "LczArmory",
    "Lcz173",
    "LczGlassroom",
    "Lcz330",
    "Lcz914",
    "LczGreenhouse",
    "LczAirlock",
    "HczCheckpointToEntranceZone",
    "HczCheckpointA",
    "HczCheckpointB",
    "HczWarhead",
    "Hcz049",
    "Hcz079",
    "Hcz096",
    "Hcz106",
    "Hcz939",
    "HczMicroHID",
    "HczArmory",
    "HczServers",
    "HczTesla",
    "EzCollapsedTunnel",
    "EzGateA",
    "EzGateB",
    "EzRedroom",
    "EzEvacShelter",
    "EzIntercom",
    "EzOfficeStoried",
    "EzOfficeLarge",
    "EzOfficeSmall",
    "SzExterior",
    "Pocket",
    "HczTestroom",
    "Hcz127",
    "HczAcroamaticAbatement",
    "HczWaysideIncinerator",
    "HczRampTunnel",
    "LczCheckpointC",
    "HczCheckpointC",
    "LczGreenhouse2",
    "Hcz953",
    "SzGateA",
    "SzGateB",
    "SzCassie",
    "SzGarage",
];

impl World {
    pub(crate) fn room_list(&self) -> Result<String, String> {
        let mut counts = [0; ROOMS.len()];
        for placed in &self.layout.rooms {
            let name = placed.room.name as usize;
            if name != 0 && name < ROOMS.len() {
                counts[name] += 1;
            }
        }
        let mut text = "--- RID List ---".to_string();
        if counts.iter().all(|&count| count == 0) {
            return Err("There are no rooms!".into());
        }
        for (name, count) in ROOMS.iter().zip(counts) {
            if count > 0 {
                write!(text, "\n- {name} ({count})").unwrap();
            }
        }
        Ok(text)
    }

    pub(crate) fn teleport_to_room(
        &mut self,
        srv: &mut Server,
        id: u32,
        name: &str,
    ) -> Result<String, String> {
        let name = name
            .parse::<usize>()
            .ok()
            .or_else(|| ROOMS.iter().position(|s| s.eq_ignore_ascii_case(name)))
            .filter(|&i| i != 0)
            .ok_or("Room not defined.")?;
        let mut options = Vec::new();
        for placed in self
            .layout
            .rooms
            .iter()
            .filter(|p| p.room.name as usize == name)
        {
            let [x, y, z] = placed.position;
            let room = room_coords(placed.position);
            let door = self.doors.list.iter().find(|d| {
                if d.kind != Kind::Breakable || d.ignore_remote_admin() {
                    return false;
                }
                let p = d.position;
                [(0., 1.), (0., -1.), (-1., 0.), (1., 0.)]
                    .into_iter()
                    .any(|(dx, dz)| room_coords([p.x + dx, p.y, p.z + dz]) == room)
            });
            options.push(if let Some(d) = door {
                let p = d.position;
                let (dx, dz) = (x - p.x, z - p.z);
                let dist = dx.hypot(dz).max(f32::EPSILON);
                [p.x + dx / dist, p.y + 1., p.z + dz / dist]
            } else {
                [x, y + 1., z]
            });
        }
        if options.is_empty() {
            return Err("Room couldn't be found.".into());
        }
        let index = crate::unity_random::stream().int(0, options.len() as i32) as usize;
        if !self.override_position(srv, id, options[index]) {
            return Err("Your current character role does not support this operation.".into());
        }
        Ok("You have been teleported.".into())
    }
}
