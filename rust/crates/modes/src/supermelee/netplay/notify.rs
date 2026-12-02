//! Setup notifications borrow values, never menu or team storage.
use super::{netconnection::NetConnection, packet::Packet, session::SessionCore};
use crate::supermelee::types::{FleetSlot, MeleeShip, MELEE_FLEET_SIZE};
use std::ffi::CStr;
use uqm_engine::battle::net::NetState;

fn side(conn: &NetConnection, player: usize) -> u8 {
    u8::from(player == conn.player)
}
impl SessionCore {
    fn notify_setup(&self, mut packet: impl FnMut(&NetConnection) -> Packet) {
        self.each(|conn| {
            if conn.state == NetState::InSetup {
                assert!(!conn.local_confirmed());
                conn.queue(packet(conn));
            }
            true
        });
    }
    pub fn notify_ship(&self, player: usize, slot: FleetSlot, ship: MeleeShip) {
        assert!(ship.is_valid());
        self.notify_setup(|conn| Packet::Fleet {
            side: side(conn, player),
            ships: vec![(slot.wire_index(), ship as u8)],
        });
    }
    pub(crate) fn notify_name(&self, player: usize, name: &CStr) {
        self.notify_setup(|conn| Packet::TeamName {
            side: side(conn, player),
            name: name.to_bytes().to_vec(),
        });
    }
    pub(crate) fn notify_fleet(&self, player: usize, ships: &[MeleeShip; MELEE_FLEET_SIZE]) {
        assert!(ships.iter().all(|ship| ship.is_valid()));
        self.notify_setup(|conn| Packet::Fleet {
            side: side(conn, player),
            ships: FleetSlot::all()
                .zip(ships)
                .map(|(slot, ship)| (slot.wire_index(), *ship as u8))
                .collect(),
        });
    }
    pub fn notify_seed(&self, player: usize, seed: u32) {
        let mut conn = self
            .connection_mut(player)
            .unwrap_or_else(|| panic!("seed connection"));
        assert_eq!(conn.state, NetState::PreBattle);
        conn.queue(Packet::SeedRandom(seed));
        conn.flags.random_seed = true;
    }
}
