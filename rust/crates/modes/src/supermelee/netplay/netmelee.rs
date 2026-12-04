//! Session-owned connection orchestration and protocol waits.
use super::{
    netconnection::{Effect, Event, NetConnection},
    packet::Packet,
};
use uqm_engine::battle::net::NetState;

impl super::session::SessionCore {
    pub(super) fn has_peers(&self) -> bool {
        self.connections.iter().any(|conn| conn.borrow().is_some())
    }
    pub(super) fn for_connected_peer(&self, mut action: impl FnMut(&mut NetConnection)) {
        for player in 0..2 {
            if let Some(mut conn) = self
                .connection_mut(player)
                .filter(|conn| conn.flags.connected)
            {
                action(&mut conn);
            }
        }
    }
    pub fn open_player_network_connection(&self, player: u16, emit: &mut dyn FnMut(Event)) -> bool {
        let player = usize::from(player);
        assert!(self.connections[player].borrow().is_none());
        let mut conn = NetConnection::new(player, self.options.peer[player].clone());
        conn.state = NetState::Connecting;
        let result = if conn.options.server {
            self.transport.borrow_mut().listen(&conn.options.port)
        } else {
            self.transport
                .borrow_mut()
                .connect(&conn.options.host, &conn.options.port)
        };
        match result {
            Ok(socket) => conn.socket = Some(socket),
            Err(_) => {
                emit(self.event(player, Effect::Error));
                return false;
            }
        }
        *self.connections[player].borrow_mut() = Some(conn);
        true
    }
    pub fn close_player_with(&self, player: usize, emit: &mut dyn FnMut(Event)) {
        let identity = self
            .connection(player)
            .unwrap_or_else(|| panic!("close absent connection"))
            .identity
            .clone();
        self.disconnect(player, emit);
        let mut entry = self.connections[player].borrow_mut();
        if entry.as_ref().is_some_and(|conn| conn.is_peer(&identity)) {
            *entry = None;
        }
    }
    pub fn close_player_network_connection(&self, player: u16, emit: &mut dyn FnMut(Event)) {
        self.close_player_with(usize::from(player), emit);
    }
    pub fn close_all_connections(&self, emit: &mut dyn FnMut(Event)) {
        for player in 0..2 {
            if self.connection(player).is_some() {
                self.close_player_network_connection(player as u16, emit);
            }
        }
    }
    pub fn close_disconnected_connections(&self, emit: &mut dyn FnMut(Event)) {
        for player in 0..2 {
            if self
                .connection(player)
                .is_some_and(|conn| !conn.flags.connected)
            {
                self.close_player_network_connection(player as u16, emit);
            }
        }
    }
    pub(super) fn disconnect(&self, player: usize, emit: &mut dyn FnMut(Event)) {
        let (socket, identity) = {
            let mut conn = self
                .connection_mut(player)
                .unwrap_or_else(|| panic!("disconnect absent connection"));
            if conn.flags.disconnected {
                return;
            }
            conn.flags.connected = false;
            conn.flags.disconnected = true;
            (conn.socket.take(), conn.identity.clone())
        };
        if let Some(socket) = socket {
            self.transport.borrow_mut().close(socket);
        }
        emit(self.event(player, Effect::Closed));
        if let Some(mut conn) = self
            .connection_mut(player)
            .filter(|conn| conn.is_peer(&identity))
        {
            conn.state = NetState::Unconnected;
        }
    }
    pub(super) fn flush_player(&self, player: usize) -> std::io::Result<()> {
        let socket = {
            let Some(conn) = self.connection(player).filter(|conn| conn.flags.connected) else {
                return Ok(());
            };
            conn.socket
                .unwrap_or_else(|| panic!("send without transport"))
        };
        self.connection_mut(player)
            .unwrap_or_else(|| panic!("flush connection"))
            .queue
            .flush(|bytes| self.transport.borrow_mut().send(socket, bytes))
    }
    pub fn flush_packet_queues(&self, emit: &mut dyn FnMut(Event)) {
        for player in 0..2 {
            if let Err(error) = self.flush_player(player) {
                if error.kind() != std::io::ErrorKind::WouldBlock {
                    self.close_player_network_connection(player as u16, emit);
                }
            }
        }
    }
    pub fn confirm_connections(&self) {
        self.for_connected_peer(|conn| {
            if conn.state == NetState::InSetup {
                conn.confirm();
            }
        });
    }
    pub fn cancel_confirmations(&self) {
        self.for_connected_peer(|conn| {
            if conn.state == NetState::InSetup {
                conn.cancel_confirmation();
            }
        });
    }
    pub fn all_connected(&self) -> bool {
        (0..2).all(|player| {
            self.connection(player)
                .is_none_or(|conn| conn.flags.connected)
        })
    }
    pub(super) fn negotiated_delay(&self) -> usize {
        (0..2)
            .filter_map(|player| self.connection(player))
            .filter(|conn| conn.flags.connected)
            .map(|conn| conn.flags.input_delay.max(self.options.input_delay))
            .max()
            .unwrap_or(0)
    }
    pub(crate) fn announce_input_delay(&self) {
        self.queue_all(Packet::InputDelay(self.options.input_delay as u32));
    }
    pub(super) fn cancel_ship_selection(&self) {
        self.for_connected_peer(|conn| {
            conn.state = NetState::InterBattle;
        });
    }
    pub(super) fn reset_connections(&self, reason: u32, emit: &mut dyn FnMut(Event)) {
        for player in 0..2 {
            let events = self
                .connection_mut(player)
                .filter(|conn| conn.flags.connected)
                .map(|mut conn| conn.local_reset(reason))
                .unwrap_or_default();
            self.apply_effects(player, events, emit);
        }
    }
    pub(super) fn queue_all(&self, packet: Packet) {
        self.for_connected_peer(|conn| {
            conn.queue(packet.clone());
        });
    }
}
