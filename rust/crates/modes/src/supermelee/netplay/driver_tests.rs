use super::{netconnection::NetConnection, packet::Packet, NetplaySession, ResetReason};
use crate::supermelee::types::{FleetSlot, MeleeShip};
use uqm_engine::battle::net::NetState;
use uqm_engine::battle::net::{ProtocolDriver, ProtocolNotice, ProtocolNoticeKind, ProtocolPoll};
use uqm_engine::{
    host::{Connection, Net},
    network::loopback::LoopbackNet,
};

struct Driver<'a> {
    renderer: uqm_engine::graphics::renderer::Renderer,
    receive: &'a mut dyn FnMut(ProtocolNotice),
    before_wait: &'a mut dyn FnMut(),
    waits: usize,
}
impl ProtocolDriver for Driver<'_> {
    fn renderer(&self) -> &uqm_engine::graphics::renderer::Renderer {
        &self.renderer
    }
    fn notice(&mut self, notice: ProtocolNotice) {
        (self.receive)(notice);
    }
    fn wait(&mut self, poll: &mut ProtocolPoll<'_>) {
        self.waits += 1;
        (self.before_wait)();
        assert!(!poll(self));
    }
    fn reseed(&mut self, seed: u32) {
        panic!("unexpected peer seed {seed}");
    }
}

fn connected() -> (NetplaySession, LoopbackNet, Connection) {
    connected_in(NetState::SelectShip, true)
}

fn connected_in(state: NetState, battle_active: bool) -> (NetplaySession, LoopbackNet, Connection) {
    let (mut local, mut remote) = LoopbackNet::pair();
    let socket = local.listen("21837").unwrap();
    let peer = remote.connect("localhost", "21837").unwrap();
    let session = NetplaySession::with_net(local);
    let mut conn = NetConnection::new(0, Default::default());
    conn.socket = Some(socket);
    conn.state = state;
    conn.flags.connected = true;
    conn.battle_active = battle_active;
    *session.connections[0].borrow_mut() = Some(conn);
    (session, remote, peer)
}

#[test]
#[serial_test::serial]
fn loopback_stream_reassembles_each_split_of_two_coalesced_frames() {
    let wire = [
        Packet::BattleInput(1).encode(),
        Packet::BattleInput(2).encode(),
    ]
    .concat();
    let frame_len = Packet::BattleInput(0).encode().len();
    for split in 1..wire.len() {
        let (session, mut remote, peer) = connected();
        session.connection_mut(0).unwrap().state = NetState::InBattle;
        session.init_battle_input_buffers();
        assert_eq!(remote.send(peer, &wire[..split]).unwrap(), split);
        let mut emit = |event| panic!("unexpected input event: {event:?}");
        session.net_input_with(
            &uqm_engine::graphics::renderer::Renderer::new(),
            0,
            &mut emit,
        );
        assert_eq!(
            session.connection(0).unwrap().packets_received,
            usize::from(split >= frame_len)
        );
        assert_eq!(
            remote.send(peer, &wire[split..]).unwrap(),
            wire.len() - split
        );
        session.net_input_with(
            &uqm_engine::graphics::renderer::Renderer::new(),
            0,
            &mut emit,
        );
        assert_eq!(session.connection(0).unwrap().packets_received, 2);
        assert_eq!(session.pop_input(0), Some(1));
        assert_eq!(session.pop_input(0), Some(2));
        assert_eq!(session.pop_input(0), None);
    }
}

#[test]
#[serial_test::serial]
fn drained_eof_delivers_complete_setup_frames_once_before_close() {
    let (session, mut remote, peer) = connected();
    session.connection_mut(0).unwrap().state = NetState::InSetup;
    let first = Packet::TeamName {
        side: 0,
        name: b"first team".to_vec(),
    };
    let second = Packet::TeamName {
        side: 1,
        name: b"second team".to_vec(),
    };
    let wire = [first.encode(), second.encode()].concat();
    assert_eq!(remote.send(peer, &wire).unwrap(), wire.len());
    remote.close(peer);

    let mut events = Vec::new();
    session.net_input_with(
        &uqm_engine::graphics::renderer::Renderer::new(),
        0,
        &mut |event| events.push(event),
    );

    assert_eq!(
        events.iter().map(|event| &event.effect).collect::<Vec<_>>(),
        [
            &super::netconnection::Effect::TeamName {
                side: 0,
                name: c"first team".to_owned(),
            },
            &super::netconnection::Effect::TeamName {
                side: 1,
                name: c"second team".to_owned(),
            },
            &super::netconnection::Effect::Closed,
        ]
    );
    let conn = session.connection(0).unwrap();
    assert_eq!(conn.packets_received, 2);
    assert!(conn.read_buffer.is_empty());
    assert!(conn.flags.disconnected);

    session.net_input_with(
        &uqm_engine::graphics::renderer::Renderer::new(),
        0,
        &mut |event| events.push(event),
    );
    assert_eq!(events.len(), 3);
    assert_eq!(session.connection(0).unwrap().packets_received, 2);
}

#[test]
fn selection_notice_is_immediate_and_does_not_hold_the_connection() {
    let (session, _, _) = connected();
    let net = session.battle_net();
    let mut available = [[false; 14]; 2];
    available[0][3] = true;
    net.begin_selection(1, available);
    let mut seen = Vec::new();
    let mut receive = |notice: ProtocolNotice| {
        assert_eq!(net.selected(0), Some(3));
        let mut conn = session.connection_mut(0).unwrap();
        assert_eq!(conn.packets_received, 1);
        conn.state = NetState::InterBattle;
        seen.push(notice);
    };
    let mut before_wait = || panic!("selection must not wait");
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };
    assert_eq!(
        session.dispatch(0, &Packet::SelectShip(3), &mut |event| session
            .effect(event, &mut driver)),
        Ok(())
    );
    assert_eq!(
        seen,
        [ProtocolNotice {
            player: 0,
            battle_active: true,
            kind: ProtocolNoticeKind::ShipSelected
        }]
    );
    assert_eq!(session.connection(0).unwrap().state, NetState::InterBattle);
}

#[test]
fn reset_reply_is_flushed_before_the_borrowed_notice_handler() {
    let (session, mut remote, peer) = connected();
    let mut seen = Vec::new();
    let mut receive = |notice: ProtocolNotice| {
        let mut bytes = [0; 8];
        let count = remote.recv(peer, &mut bytes).unwrap();
        assert_eq!(
            Packet::decode(&bytes[..count]).unwrap(),
            (Packet::Reset(1), count)
        );
        assert!(session.connection_mut(0).unwrap().queue.is_empty());
        seen.push(notice.kind);
    };
    let mut before_wait = || panic!("reset must not wait");
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };
    session.battle_net().reset(1, &mut driver);
    assert_eq!(
        seen,
        [ProtocolNoticeKind::Reset {
            reason: 1,
            remote: false
        }]
    );
}

#[test]
fn ready_exchange_uses_the_supplied_wait_frame() {
    let (session, mut remote, peer) = connected();
    let mut receive = |notice| panic!("ready exchange emitted an unexpected notice: {notice:?}");
    let mut before_wait = || {
        let mut bytes = [0; 8];
        let count = remote.recv(peer, &mut bytes).unwrap();
        assert_eq!(
            Packet::decode(&bytes[..count]).unwrap(),
            (Packet::Ready, count)
        );
        remote.send(peer, &Packet::Ready.encode()).unwrap();
    };
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };
    assert!(session
        .battle_net()
        .negotiate(true, NetState::InterBattle, &mut driver));
    assert_eq!(driver.waits, 1);
    assert_eq!(session.connection(0).unwrap().state, NetState::InterBattle);
    assert_eq!(session.connection(0).unwrap().ready_generation, 1);
}

fn read_frame_and_disconnect(remote: &mut LoopbackNet, peer: Connection, expected: Packet) {
    let mut bytes = [0; 16];
    let count = remote
        .recv(peer, &mut bytes)
        .unwrap_or_else(|error| panic!("read setup frame: {error}"));
    assert_eq!(&bytes[..count], expected.encode().as_slice());
    remote.close(peer);
}

#[test]
#[serial_test::serial]
fn setup_ready_wait_fails_on_loopback_disconnect() {
    let (session, mut remote, peer) = connected_in(NetState::PreBattle, false);
    let mut seen = Vec::new();
    let mut receive = |notice: ProtocolNotice| seen.push(notice);
    let mut before_wait = || read_frame_and_disconnect(&mut remote, peer, Packet::Ready);
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };

    assert!(!session.negotiate_ready_connections(true, NetState::InterBattle, &mut driver));
    assert_eq!(driver.waits, 1);
    assert_eq!(
        seen,
        [ProtocolNotice {
            player: 0,
            battle_active: false,
            kind: ProtocolNoticeKind::Closed,
        }]
    );
    let conn = session
        .connection(0)
        .unwrap_or_else(|| panic!("closed peer"));
    assert_eq!(conn.state, NetState::Unconnected);
    assert_eq!(conn.ready_generation, 0);
}

#[test]
#[serial_test::serial]
fn setup_reset_wait_fails_when_loopback_peer_disconnects_without_replying() {
    let (session, mut remote, peer) = connected_in(NetState::PreBattle, false);
    let reason = ResetReason::ManualReset;
    let mut seen = Vec::new();
    let mut receive = |notice: ProtocolNotice| seen.push(notice.kind);
    let mut before_wait =
        || read_frame_and_disconnect(&mut remote, peer, Packet::Reset(reason as u16));
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };

    assert!(!session.wait_reset_connections(NetState::InSetup, &mut driver));
    assert_eq!(driver.waits, 1);
    assert_eq!(
        seen,
        [
            ProtocolNoticeKind::Reset {
                reason: reason as u32,
                remote: false
            },
            ProtocolNoticeKind::Closed,
        ]
    );
    let conn = session
        .connection(0)
        .unwrap_or_else(|| panic!("closed peer"));
    assert_eq!(conn.state, NetState::Unconnected);
    assert_eq!(conn.reset_generation, 0);
}

#[test]
fn reset_reports_a_failed_reply_before_the_reset_notice() {
    let (session, mut remote, peer) = connected();
    remote.close(peer);
    let mut seen = Vec::new();
    let mut receive = |notice: ProtocolNotice| {
        let state = session.connection_mut(0).map(|conn| conn.state);
        seen.push((notice.kind, state));
    };
    let mut before_wait = || panic!("reset must not wait");
    let mut driver = Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive: &mut receive,
        before_wait: &mut before_wait,
        waits: 0,
    };
    session.battle_net().reset(1, &mut driver);
    assert_eq!(
        seen,
        [
            (ProtocolNoticeKind::Closed, Some(NetState::SelectShip)),
            (
                ProtocolNoticeKind::Reset {
                    reason: 1,
                    remote: false
                },
                None
            ),
        ]
    );
}

#[test]
fn fleet_effects_keep_valid_prefix_order_before_invalid_slot_rejection() {
    let session = NetplaySession::default();
    let mut conn = NetConnection::new(0, Default::default());
    conn.state = NetState::InSetup;
    *session.connections[0].borrow_mut() = Some(conn);
    let mut events = Vec::new();

    let result = session.dispatch(
        0,
        &Packet::Fleet {
            side: 0,
            ships: vec![(2, 3), (14, 4)],
        },
        &mut |event| events.push(event),
    );

    assert_eq!(result, Err(super::netconnection::Rejected));
    assert_eq!(
        events
            .into_iter()
            .map(|event| event.effect)
            .collect::<Vec<_>>(),
        [super::netconnection::Effect::Ship {
            side: 0,
            slot: FleetSlot::new(2).unwrap(),
            ship: MeleeShip::Chmmr,
        }]
    );
}

#[test]
fn effect_callback_may_close_its_peer_without_later_effects_using_it() {
    let session = NetplaySession::default();
    let mut conn = NetConnection::new(0, Default::default());
    conn.state = NetState::PreBattle;
    *session.connections[0].borrow_mut() = Some(conn);

    let result = session.dispatch(0, &Packet::SeedRandom(41), &mut |event| {
        assert_eq!(event.effect, super::netconnection::Effect::Seed(41));
        session.connections[0].borrow_mut().take();
    });

    assert_eq!(result, Ok(()));
    assert!(session.connection(0).is_none());
}
