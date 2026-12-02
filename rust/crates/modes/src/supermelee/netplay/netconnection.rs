//! Owned protocol state for one remote player.
use super::{checkbuf::ChecksumBuffer, packet::Packet, packetq::PacketQueue};
use crate::supermelee::{
    netplay::{CHECKSUM_INTERVAL, READ_BUFFER_SIZE},
    types::{FleetSlot, MeleeShip},
};
use std::{ffi::CString, rc::Rc};
use uqm_engine::battle::net::NetState;

#[derive(Debug, Clone)]
pub struct PeerOptions {
    pub server: bool,
    pub host: String,
    pub port: String,
}
impl Default for PeerOptions {
    fn default() -> Self {
        Self {
            server: true,
            host: "localhost".into(),
            port: "21837".into(),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Options {
    pub peer: [PeerOptions; 2],
    pub input_delay: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            peer: std::array::from_fn(|_| PeerOptions::default()),
            input_delay: 2,
        }
    }
}
#[derive(Debug, Default)]
struct ResetExchange {
    local: bool,
    remote: bool,
    next: Option<NetState>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum LocalConfirmation {
    #[default]
    Idle,
    Confirmed,
    Canceling,
    Reconfirming,
}

#[derive(Debug, Default)]
struct Confirmation {
    local: LocalConfirmation,
    remote: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Ready {
    #[default]
    Idle,
    Local(ReadyAction),
    Remote,
}

#[derive(Debug, Default)]
pub struct Flags {
    pub connected: bool,
    pub disconnected: bool,
    pub discriminant: bool,
    pub random_seed: bool,
    pub input_delay: usize,
    pub checksum_interval: usize,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ReadyAction {
    EnterSetup,
    Transition(NetState),
    EndBattle,
    EndBattle2,
}
/// A packet the protocol refuses; the connection reports an error and closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejected;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    ResetSentTeams,
    ShipSelected,
    EndBattle,
    FinishReset,
    Connected,
    Closed,
    Error,
    Bootstrap,
    ConfirmationCancelled,
    Ship {
        side: u16,
        slot: FleetSlot,
        ship: MeleeShip,
    },
    TeamName {
        side: u16,
        name: CString,
    },
    Seed(u32),
    Abort(u32),
    Reset {
        reason: u32,
        remote: bool,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub player: usize,
    pub battle_active: bool,
    pub effect: Effect,
}
#[derive(Debug)]
pub struct NetConnection {
    // The slot and even the transport handle can be reused during a callback.
    pub(super) identity: Rc<()>,
    pub socket: Option<uqm_engine::host::Connection>,
    pub player: usize,
    pub state: NetState,
    pub flags: Flags,
    confirmation: Confirmation,
    ready: Ready,
    reset: ResetExchange,
    pub ready_generation: usize,
    pub reset_generation: usize,
    pub options: PeerOptions,
    pub queue: PacketQueue,
    pub packets_received: usize,
    pub packet_types_received: [usize; 18],
    pub checksums: ChecksumBuffer,
    pub read_buffer: Vec<u8>,
    pub battle_active: bool,
    pub end_frame_count: u32,
}
impl NetConnection {
    pub fn new(player: usize, options: PeerOptions) -> Self {
        Self {
            identity: Rc::new(()),
            socket: None,
            player,
            state: NetState::Unconnected,
            flags: Flags {
                checksum_interval: CHECKSUM_INTERVAL,
                ..Flags::default()
            },
            confirmation: Confirmation::default(),
            ready: Ready::default(),
            reset: ResetExchange::default(),
            ready_generation: 0,
            reset_generation: 0,
            options,
            queue: PacketQueue::default(),
            packets_received: 0,
            packet_types_received: [0; 18],
            checksums: ChecksumBuffer::default(),
            read_buffer: Vec::with_capacity(READ_BUFFER_SIZE),
            battle_active: false,
            end_frame_count: 0,
        }
    }
    pub(super) fn is_peer(&self, identity: &Rc<()>) -> bool {
        Rc::ptr_eq(&self.identity, identity)
    }

    pub fn queue(&mut self, packet: Packet) {
        assert!(self.flags.connected);
        self.queue.push(packet);
    }
    pub fn event(&self, effect: Effect) -> Event {
        Event {
            player: self.player,
            battle_active: self.battle_active,
            effect,
        }
    }
    pub fn ready_action(&self) -> Option<ReadyAction> {
        match self.ready {
            Ready::Local(action) => Some(action),
            _ => None,
        }
    }
    pub fn remote_is_ready(&self) -> bool {
        self.ready == Ready::Remote
    }
    pub fn local_ready(&mut self, action: ReadyAction, notify: bool, frame: u32) -> Vec<Event> {
        assert!(super::ready::meaningful(self.state));
        assert!(self.ready_action().is_none());
        if notify {
            self.queue(Packet::Ready);
        }
        if self.remote_is_ready() {
            self.both_ready(action, frame)
        } else {
            self.ready = Ready::Local(action);
            Vec::new()
        }
    }
    pub fn remote_ready(&mut self, frame: u32) -> Vec<Event> {
        assert!(super::ready::meaningful(self.state));
        assert!(!self.remote_is_ready());
        if let Some(action) = self.ready_action() {
            self.both_ready(action, frame)
        } else {
            self.ready = Ready::Remote;
            Vec::new()
        }
    }
    fn both_ready(&mut self, action: ReadyAction, frame: u32) -> Vec<Event> {
        self.ready = Ready::Idle;
        self.ready_generation += 1;
        match action {
            ReadyAction::EnterSetup => {
                self.state = NetState::InSetup;
                vec![self.event(Effect::Connected), self.event(Effect::Bootstrap)]
            }
            ReadyAction::Transition(next) => {
                self.state = next;
                Vec::new()
            }
            ReadyAction::EndBattle => {
                self.state = NetState::EndingBattle;
                let target = frame.wrapping_add(1);
                self.end_frame_count = self.end_frame_count.max(target);
                self.queue(Packet::FrameCount(target));
                vec![self.event(Effect::EndBattle)]
            }
            ReadyAction::EndBattle2 => {
                self.state = NetState::EndingBattle2;
                Vec::new()
            }
        }
    }
    pub fn local_confirmed(&self) -> bool {
        matches!(
            self.confirmation.local,
            LocalConfirmation::Confirmed | LocalConfirmation::Reconfirming
        )
    }
    pub fn remote_confirmed(&self) -> bool {
        self.confirmation.remote
    }
    pub fn confirmation_canceling(&self) -> bool {
        matches!(
            self.confirmation.local,
            LocalConfirmation::Canceling | LocalConfirmation::Reconfirming
        )
    }
    fn announce_confirmation(&mut self) {
        self.queue(if self.remote_confirmed() {
            Packet::Handshake1
        } else {
            Packet::Handshake0
        });
    }
    pub fn confirm(&mut self) -> bool {
        assert_eq!(self.state, NetState::InSetup);
        self.confirmation.local = match self.confirmation.local {
            LocalConfirmation::Idle => {
                self.announce_confirmation();
                LocalConfirmation::Confirmed
            }
            LocalConfirmation::Canceling => LocalConfirmation::Reconfirming,
            _ => return false,
        };
        true
    }
    pub fn cancel_confirmation(&mut self) -> bool {
        assert_eq!(self.state, NetState::InSetup);
        self.confirmation.local = match self.confirmation.local {
            LocalConfirmation::Confirmed => {
                self.queue(Packet::HandshakeCancel);
                LocalConfirmation::Canceling
            }
            LocalConfirmation::Reconfirming => LocalConfirmation::Canceling,
            _ => return false,
        };
        true
    }
    pub(super) fn receive_confirmation(&mut self, packet: &Packet) -> Result<(), Rejected> {
        if self.state != NetState::InSetup {
            return Err(Rejected);
        }
        match packet {
            Packet::Handshake0 if !self.remote_confirmed() => {
                self.confirmation.remote = true;
                if self.confirmation.local == LocalConfirmation::Confirmed {
                    self.queue(Packet::Handshake1);
                }
            }
            Packet::Handshake1 if self.confirmation_canceling() => {
                self.confirmation.remote = true;
            }
            Packet::Handshake1 if self.local_confirmed() => {
                if !self.remote_confirmed() {
                    self.queue(Packet::Handshake1);
                }
                self.confirmation = Confirmation::default();
                self.state = NetState::PreBattle;
            }
            Packet::HandshakeCancel if self.remote_confirmed() => {
                self.confirmation.remote = false;
                self.queue(Packet::HandshakeCancelAck);
            }
            Packet::HandshakeCancelAck if self.confirmation_canceling() => {
                self.confirmation.local = if self.local_confirmed() {
                    self.announce_confirmation();
                    LocalConfirmation::Confirmed
                } else {
                    LocalConfirmation::Idle
                };
            }
            _ => return Err(Rejected),
        }
        Ok(())
    }

    pub fn local_reset_pending(&self) -> bool {
        self.reset.local
    }
    pub fn remote_reset_pending(&self) -> bool {
        self.reset.remote
    }
    pub fn reset_next(&self) -> Option<NetState> {
        self.reset.next
    }
    pub fn register_reset(&mut self, next: NetState) {
        self.reset.next = Some(next);
        self.reset_complete();
    }
    pub(super) fn reset_complete(&mut self) {
        if self.reset.local && self.reset.remote {
            if let Some(next) = self.reset.next.take() {
                self.reset = ResetExchange::default();
                self.reset_generation += 1;
                self.state = next;
            }
        }
    }
    pub fn local_reset(&mut self, reason: u32) -> Vec<Event> {
        assert!(!self.reset.local);
        self.reset.local = true;
        if self.reset.remote {
            self.reset_complete();
            Vec::new()
        } else {
            self.queue(Packet::Reset(reason as u16));
            self.reset_feedback(reason, false)
        }
    }
    pub fn remote_reset(&mut self, reason: u32) -> Vec<Event> {
        assert!(!self.reset.remote);
        self.reset.remote = true;
        if !self.reset.local {
            self.queue(Packet::Reset(reason as u16));
            self.reset.local = true;
            let mut effects = self.reset_feedback(reason, true);
            if effects.is_empty() {
                self.reset_complete();
            } else {
                effects.push(self.event(Effect::FinishReset));
            }
            effects
        } else {
            self.reset_complete();
            Vec::new()
        }
    }
    fn reset_feedback(&self, reason: u32, remote: bool) -> Vec<Event> {
        if matches!(
            self.state,
            NetState::PreBattle
                | NetState::InterBattle
                | NetState::SelectShip
                | NetState::InBattle
                | NetState::EndingBattle
                | NetState::EndingBattle2
        ) {
            vec![self.event(Effect::Reset { reason, remote })]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supermelee::netplay::{packethandlers, NetplaySession};

    #[test]
    fn a_remote_only_reset_rejects_setup_traffic_before_it_can_change_confirmation() {
        let session = NetplaySession::default();
        let mut conn = NetConnection::new(0, PeerOptions::default());
        conn.state = NetState::InSetup;
        conn.flags.connected = true;
        conn.reset.remote = true;
        let (events, result) = packethandlers::handle(&session, &mut conn, &Packet::Handshake0);
        assert_eq!(result, Err(Rejected));
        assert!(events.is_empty());
        assert!(!conn.remote_confirmed());
        assert!(conn.queue.is_empty());
    }
}
