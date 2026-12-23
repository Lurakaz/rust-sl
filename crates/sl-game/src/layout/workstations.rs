//! WorkstationController and the server-side range check used for attachment changes.
use super::{Part, Spawn, Vec3, World};
use crate::state::Workstation;
use rapier3d::prelude::Point;
use sl_core::Server;

const OFFLINE: u8 = 0;
const POWERING_UP: u8 = 1;
const POWERING_DOWN: u8 = 2;
const ONLINE: u8 = 3;

pub(super) struct Station {
    net: u32,
    component: usize,
    position: Vec3,
    activate: u8,
    collider: Vec3,
    status: u8,
    since: f64,
    known: Option<u32>,
}

impl Station {
    fn in_range(&self, world: &World, srv: &Server, id: u32) -> bool {
        world.current_role(id).is_some_and(|r| r.role.is_alive())
            && srv.identity(id).is_some_and(|p| {
                self.position
                    .into_iter()
                    .zip(p.position)
                    .all(|(a, b)| (a - b).abs() < 2.4)
            })
    }
}

impl World {
    pub(super) fn bind_station(&mut self, net: u32, component: usize, part: &Part, spawn: &Spawn) {
        let activate = part.activate.expect("ActivateCollider");
        let point = part
            .colliders
            .iter()
            .rev()
            .find(|p| p.0 == activate)
            .expect("activation point")
            .1;
        let world = |p: Vec3| (spawn.room_pose * Point::from(p)).coords.into();
        self.layout.stations.push(Station {
            net,
            component,
            position: world(part.pose.expect("station transform").0),
            activate,
            collider: world(point),
            status: part.initial[0],
            since: 0.,
            known: None,
        });
    }

    fn set_station_status(&mut self, i: usize, value: u8, now: f64) {
        let s = &mut self.layout.stations[i];
        let (net, component) = (s.net, s.component);
        s.status = value;
        s.since = now;
        self.edit::<Workstation>(net, component, 1).status = value;
    }

    pub(crate) fn interact_station(
        &mut self,
        srv: &Server,
        player: u32,
        net: u32,
        collider: u8,
    ) -> bool {
        let Some(i) = self.layout.stations.iter().position(|s| s.net == net) else {
            return false;
        };
        let s = &self.layout.stations[i];
        if s.status == OFFLINE
            && s.activate == collider
            && self.verify_facility_interaction(srv, player, s.collider)
        {
            self.set_station_status(i, POWERING_UP, srv.local_time());
        }
        true
    }

    pub(crate) fn any_workstation_nearby(&self, srv: &Server, id: u32) -> bool {
        self.layout
            .stations
            .iter()
            .any(|s| s.status == ONLINE && s.in_range(self, srv, id))
    }

    pub(crate) fn update_stations(&mut self, srv: &Server, now: f64) {
        for i in 0..self.layout.stations.len() {
            let s = &self.layout.stations[i];
            let elapsed = now - s.since;
            match s.status {
                POWERING_UP if elapsed > 1. => self.set_station_status(i, ONLINE, now),
                POWERING_DOWN if elapsed > 2.5 => self.set_station_status(i, OFFLINE, now),
                ONLINE if elapsed >= 30. => self.set_station_status(i, POWERING_DOWN, now),
                ONLINE if elapsed > 5. => {
                    let user = s.known.filter(|&id| s.in_range(self, srv, id)).or_else(|| {
                        self.sessions
                            .keys()
                            .copied()
                            .filter(|&id| s.in_range(self, srv, id))
                            .min()
                    });
                    if let Some(id) = user {
                        let s = &mut self.layout.stations[i];
                        s.known = Some(id);
                        s.since = now;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory::ItemType, roles::RoleTypeId as Role, test_support::Lobby};

    #[tokio::test]
    async fn power_cycle_uses_strict_thresholds_and_an_axis_aligned_range() {
        let mut l = Lobby::new(1, Default::default()).await;
        l.world.generate_layout(&mut l.server, 1);
        let player = l.players[0];
        l.set_role(player, Role::FacilityGuard);
        let w = &mut l.world;
        let srv = &mut l.server;
        let s = &w.layout.stations[0];
        let (net, component, activate, point, position) =
            (s.net, s.component, s.activate, s.collider, s.position);
        let t = srv.local_time();
        srv.identity_mut(player).unwrap().position = point;
        assert!(w.interact_station(srv, player, net, activate));
        w.update_stations(srv, t + 1.);
        assert_eq!(
            w.get::<Workstation>(net, component).unwrap().status,
            POWERING_UP
        );
        let serial = w
            .inventory(player)
            .unwrap()
            .items
            .iter()
            .find(|(_, item)| item.kind == ItemType::GunFSP9)
            .unwrap()
            .0;
        w.server_select_item(srv, player, serial);
        let request = 0x1234;
        w.change_workstation_attachments(srv, player, request);
        assert_ne!(
            w.sessions[&player]
                .settings
                .attachments
                .get(&(ItemType::GunFSP9 as u8)),
            Some(&request)
        );
        w.update_stations(srv, t + 1.125);
        srv.identity_mut(player).unwrap().position = position.map(|x| x + 2.3);
        assert!(w.any_workstation_nearby(srv, player));
        w.change_workstation_attachments(srv, player, request);
        assert_eq!(
            w.sessions[&player].settings.attachments[&(ItemType::GunFSP9 as u8)],
            request
        );
        w.update_stations(srv, t + 7.);
        assert_eq!(w.layout.stations[0].known, Some(player));
        srv.identity_mut(player).unwrap().position = position.map(|x| x + 3.);
        assert!(!w.any_workstation_nearby(srv, player));
        w.update_stations(srv, t + 36.);
        assert_eq!(w.layout.stations[0].status, ONLINE);
        w.update_stations(srv, t + 37.);
        assert_eq!(w.layout.stations[0].status, POWERING_DOWN);
        w.update_stations(srv, t + 39.5);
        assert_eq!(w.layout.stations[0].status, POWERING_DOWN);
        w.update_stations(srv, t + 39.625);
        assert_eq!(w.layout.stations[0].status, OFFLINE);
    }
}
