//! Bounded stream framing; effects run between packets without a connection borrow.
use super::{
    netconnection::{Effect, Event, ReadyAction, Rejected},
    packet::{DecodeError, Packet},
    session::SessionCore,
};
use crate::supermelee::netplay::READ_BUFFER_SIZE;
use std::{io, rc::Rc};
use uqm_engine::battle::net::NetState;

impl SessionCore {
    pub(super) fn dispatch(
        &self,
        player: usize,
        packet: &Packet,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), Rejected> {
        let (events, result) = {
            let mut conn = self
                .connection_mut(player)
                .unwrap_or_else(|| panic!("dispatch connection"));
            conn.packets_received += 1;
            conn.packet_types_received[packet.kind()] += 1;
            super::packethandlers::handle(self, &mut conn, packet)
        };
        self.apply_effects(player, events, emit);
        result
    }
    pub(super) fn apply_effects(
        &self,
        player: usize,
        effects: Vec<Effect>,
        emit: &mut dyn FnMut(Event),
    ) {
        let Some(identity) = self.connection(player).map(|conn| conn.identity.clone()) else {
            return;
        };
        for effect in effects {
            if !self.peer_present(player, &identity) {
                break;
            }
            match effect {
                Effect::EndBattle => self.announce_end_frame(player, emit),
                Effect::FinishReset => {
                    // The reset reply may have failed while reporting remote feedback.
                    self.connection_mut(player)
                        .unwrap_or_else(|| panic!("reset connection"))
                        .reset_complete();
                }
                _ => {
                    let seed = matches!(effect, Effect::Seed(_));
                    emit(self.event(player, effect));
                    if seed && self.peer_present(player, &identity) {
                        self.connection_mut(player)
                            .unwrap_or_else(|| panic!("seed connection"))
                            .flags
                            .random_seed = true;
                    }
                }
            }
        }
    }

    fn announce_end_frame(&self, player: usize, emit: &mut dyn FnMut(Event)) {
        let run = self
            .running()
            .unwrap_or_else(|| panic!("end outside a match"));
        let target = run.announce_end_frame(player);
        self.connection_mut(player)
            .unwrap_or_else(|| panic!("end connection"))
            .queue(Packet::FrameCount(target));
        // The frame-count send precedes installing the next ready exchange.
        let _ = self.flush_player(player);
        let effects = self
            .connection_mut(player)
            .unwrap_or_else(|| panic!("end connection"))
            .local_ready(ReadyAction::EndBattle2, false);
        self.apply_effects(player, effects, emit);
    }

    fn peer_present(&self, side: usize, identity: &Rc<()>) -> bool {
        self.connection(side)
            .is_some_and(|conn| conn.is_peer(identity) && !conn.flags.disconnected)
    }
    pub fn net_input_blocking(
        &self,
        renderer: &uqm_engine::graphics::renderer::Renderer,
        timeout: u32,
        emit: &mut dyn FnMut(Event),
    ) {
        self.net_input_with(
            renderer,
            timeout.min(uqm_engine::host::async_wait_ms()),
            emit,
        );
    }
    pub fn net_input_with(
        &self,
        renderer: &uqm_engine::graphics::renderer::Renderer,
        timeout: u32,
        emit: &mut dyn FnMut(Event),
    ) {
        let deadline = uqm_engine::host::Deadline::after_millis(timeout);
        let before = self.connection_progress();
        loop {
            uqm_engine::host::process_async(renderer);
            for player in 0..2 {
                if self
                    .connection(player)
                    .is_some_and(|conn| !conn.flags.disconnected)
                {
                    self.poll_connection(player, emit);
                }
            }
            self.flush_packet_queues(emit);
            uqm_engine::host::dispatch().process_callbacks();
            if self.connection_progress() != before || deadline.has_passed() {
                return;
            }
            deadline.nap();
        }
    }
    fn connection_progress(&self) -> [(NetState, usize); 2] {
        std::array::from_fn(|side| {
            self.connection(side)
                .map_or((NetState::Unconnected, 0), |conn| {
                    (conn.state, conn.packets_received)
                })
        })
    }
    fn error(&self, side: usize, identity: &Rc<()>, emit: &mut dyn FnMut(Event)) {
        emit(self.event(side, Effect::Error));
        if self.peer_present(side, identity) {
            self.disconnect(side, emit);
        }
    }
    fn poll_connection(&self, side: usize, emit: &mut dyn FnMut(Event)) {
        let conn = self
            .connection(side)
            .unwrap_or_else(|| panic!("poll connection"));
        let socket = conn
            .socket
            .unwrap_or_else(|| panic!("connection without transport"));
        let connecting = conn.state == NetState::Connecting;
        let identity = conn.identity.clone();
        drop(conn);
        if connecting {
            let result = self.transport.borrow_mut().poll(socket);
            match result {
                Ok(false) => return,
                Err(_) => {
                    self.error(side, &identity, emit);
                    return;
                }
                Ok(true) => {}
            }
            {
                let mut conn = self
                    .connection_mut(side)
                    .unwrap_or_else(|| panic!("connected connection"));
                conn.flags.discriminant = conn.options.server;
                conn.flags.connected = true;
                conn.state = NetState::Init;
            }
            emit(self.event(side, Effect::ResetSentTeams));
            if !self.peer_present(side, &identity) {
                return;
            }
            let effects = {
                let mut conn = self
                    .connection_mut(side)
                    .unwrap_or_else(|| panic!("init connection"));
                conn.queue(Packet::Init {
                    protocol: super::PROTOCOL_VERSION,
                    version: super::UQM_VERSION,
                });
                conn.local_ready(ReadyAction::EnterSetup, false)
            };
            self.apply_effects(side, effects, emit);
        }
        if self.peer_present(side, &identity)
            && self
                .connection(side)
                .is_some_and(|conn| conn.flags.connected)
        {
            self.receive(side, socket, &identity, emit);
        }
    }
    fn receive(
        &self,
        side: usize,
        socket: uqm_engine::host::Connection,
        identity: &Rc<()>,
        emit: &mut dyn FnMut(Event),
    ) {
        loop {
            let mut bytes = [0; READ_BUFFER_SIZE];
            let used = self
                .connection(side)
                .unwrap_or_else(|| panic!("receive buffer"))
                .read_buffer
                .len();
            let capacity = bytes.len() - used;
            let result = self
                .transport
                .borrow_mut()
                .recv(socket, &mut bytes[..capacity]);
            let count = match result {
                Ok(0) => {
                    self.disconnect(side, emit);
                    return;
                }
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.error(side, identity, emit);
                    return;
                }
            };
            self.connection_mut(side)
                .unwrap_or_else(|| panic!("receive buffer"))
                .read_buffer
                .extend_from_slice(&bytes[..count]);
            let mut processed = 0;
            loop {
                let decoded = {
                    let conn = self
                        .connection(side)
                        .unwrap_or_else(|| panic!("decode buffer"));
                    if processed == conn.read_buffer.len() {
                        break;
                    }
                    Packet::decode(&conn.read_buffer[processed..])
                };
                match decoded {
                    Ok((packet, length)) => {
                        let result = self.dispatch(side, &packet, emit);
                        if !self.peer_present(side, identity) {
                            return;
                        }
                        if result.is_err() {
                            self.error(side, identity, emit);
                            return;
                        }
                        processed += length;
                    }
                    Err(DecodeError::Incomplete) => break,
                    Err(_) => {
                        self.error(side, identity, emit);
                        return;
                    }
                }
            }
            if processed == 0 {
                return;
            }
            self.connection_mut(side)
                .unwrap_or_else(|| panic!("receive buffer"))
                .read_buffer
                .drain(..processed);
        }
    }
}
