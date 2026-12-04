use super::{netconnection::NetConnection, packet::Packet, NetplaySession, ResetReason};
use crate::supermelee::types::{FleetSlot, MeleeShip};
use uqm_engine::battle::net::{BattleNet, NetState};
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

type Connected = (
    NetplaySession,
    std::rc::Rc<dyn BattleNet>,
    LoopbackNet,
    Connection,
);

fn connected() -> Connected {
    connected_in(NetState::SelectShip, true)
}

fn connected_in(state: NetState, battle_active: bool) -> Connected {
    let (mut local, mut remote) = LoopbackNet::pair();
    let socket = local.listen("21837").unwrap();
    let peer = remote.connect("localhost", "21837").unwrap();
    let mut session = NetplaySession::with_net(local);
    session.options_mut().input_delay = 0;
    let mut conn = NetConnection::new(0, Default::default());
    conn.socket = Some(socket);
    conn.state = state;
    conn.flags.connected = true;
    *session.connections[0].borrow_mut() = Some(conn);
    let run = session.battle_net();
    if battle_active {
        run.begin();
    }
    (session, run, remote, peer)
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
        let (session, _net, mut remote, peer) = connected_in(NetState::InBattle, true);
        let run = session.running().unwrap_or_else(|| panic!("match dropped"));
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
        assert_eq!(run.take_input(0), Some(1));
        assert_eq!(run.take_input(0), Some(2));
        assert_eq!(run.take_input(0), None);
    }
}

#[test]
#[serial_test::serial]
fn drained_eof_delivers_complete_setup_frames_once_before_close() {
    let (session, _net, mut remote, peer) = connected();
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
    let (session, net, _, _) = connected();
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
    let (session, net, mut remote, peer) = connected();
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
    net.reset(1, &mut driver);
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
    let (session, net, mut remote, peer) = connected();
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
    assert!(net.negotiate(true, NetState::InterBattle, &mut driver));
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
    let (session, _net, mut remote, peer) = connected_in(NetState::PreBattle, false);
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
    let (session, _net, mut remote, peer) = connected_in(NetState::PreBattle, false);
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
    let (session, net, mut remote, peer) = connected();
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
    net.reset(1, &mut driver);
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

fn no_notice(notice: ProtocolNotice) {
    panic!("unexpected match notice: {notice:?}");
}

fn no_wait() {
    panic!("unexpected match wait");
}

fn test_driver<'a>(
    receive: &'a mut dyn FnMut(ProtocolNotice),
    before_wait: &'a mut dyn FnMut(),
) -> Driver<'a> {
    Driver {
        renderer: uqm_engine::graphics::renderer::Renderer::new(),
        receive,
        before_wait,
        waits: 0,
    }
}

fn loopback_peers() -> [NetplaySession; 2] {
    let (left, right) = LoopbackNet::pair();
    let a = NetplaySession::with_net(left);
    let mut b = NetplaySession::with_net(right);
    b.options_mut().peer[0].server = false;
    for session in [&a, &b] {
        assert!(session.open_player_network_connection(0, &mut |event| panic!("open: {event:?}")));
    }
    for session in [&a, &b, &a] {
        poll_setup(session);
    }
    [a, b]
}

fn poll_setup(session: &NetplaySession) {
    session.net_input_with(
        &uqm_engine::graphics::renderer::Renderer::new(),
        0,
        &mut |event| {
            use super::Effect;
            assert!(matches!(
                event.effect,
                Effect::ResetSentTeams | Effect::Connected | Effect::Bootstrap
            ));
        },
    );
}

fn agree_ready(a: &dyn BattleNet, b: &dyn BattleNet, next: NetState) {
    let mut wait = || {
        let mut receive = no_notice;
        let mut no_nested_wait = no_wait;
        let mut driver = test_driver(&mut receive, &mut no_nested_wait);
        b.poll(&mut driver);
        assert!(b.negotiate(true, next, &mut driver));
    };
    assert!(a.negotiate(true, next, &mut test_driver(&mut no_notice, &mut wait)));
}

fn exchange_lockstep(a: &dyn BattleNet, b: &dyn BattleNet, delay: usize, salt: u8) {
    let mut notice = no_notice;
    let mut wait = no_wait;
    let mut driver = test_driver(&mut notice, &mut wait);
    let world = uqm_engine::World::new();
    let activity = world.activity_control();
    for frame in 0..(3 * delay + 5) {
        let crc = 0x1234_5678 ^ frame as u32;
        let input = |frame| (frame as u8).wrapping_add(salt);
        let expected = frame.checked_sub(delay).map_or(0, input);
        for net in [a, b] {
            net.send_checksum(crc, &mut driver);
            assert_eq!(
                net.local_input(1, input(frame), &activity, &mut driver),
                expected
            );
        }
        for net in [a, b] {
            net.poll(&mut driver);
            assert_eq!(net.remote_input(0, &activity, &mut driver), expected);
            assert!(net.verify_delayed_checksum());
            net.advance_frame();
        }
    }
}

fn end_round(a: &dyn BattleNet, b: &dyn BattleNet) {
    let mut notice = no_notice;
    let mut wait = no_wait;
    let mut driver = test_driver(&mut notice, &mut wait);
    assert!(!a.end_ready(0, &mut driver));
    b.poll(&mut driver);
    assert!(!b.end_ready(0, &mut driver));
    a.flush(&mut driver);
    b.flush(&mut driver);
    a.poll(&mut driver);
    b.poll(&mut driver);
    a.poll(&mut driver);
    assert!(!a.end_ready(0, &mut driver));
    assert!(!b.end_ready(0, &mut driver));
    a.advance_frame();
    b.advance_frame();
    let mut wait = || {
        b.poll(&mut driver);
        assert!(b.end_ready(0, &mut driver));
    };
    assert!(a.end_ready(0, &mut test_driver(&mut no_notice, &mut wait)));
}

fn select_ships(a: &dyn BattleNet, b: &dyn BattleNet) {
    let mut available = [[false; 14]; 2];
    available[0][3] = true;
    for net in [a, b] {
        net.begin_selection(1, available);
    }
    agree_ready(a, b, NetState::SelectShip);
    let mut selected =
        |notice: ProtocolNotice| assert_eq!(notice.kind, ProtocolNoticeKind::ShipSelected);
    let mut wait = no_wait;
    let mut driver = test_driver(&mut selected, &mut wait);
    for net in [a, b] {
        net.ship_selected(3);
        net.flush(&mut driver);
    }
    for net in [a, b] {
        net.poll(&mut driver);
        assert_eq!(net.selected(0), Some(3));
    }
    agree_ready(a, b, NetState::InterBattle);
    a.finish_selection(true);
    b.finish_selection(true);
}

#[test]
#[serial_test::serial]
fn two_matches_reuse_loopback_peers_but_start_fresh_lockstep() {
    let [mut a, mut b] = loopback_peers();
    let sockets = [&a, &b].map(|session| session.connection(0).and_then(|conn| conn.socket));
    for (delay, salt) in [(0, 7), (35, 99)] {
        a.options_mut().input_delay = delay;
        b.options_mut().input_delay = 0;
        a.confirm_connections();
        b.confirm_connections();
        for session in [&a, &b, &a, &b] {
            session.flush_packet_queues(&mut |_| {});
            poll_setup(session);
        }
        for session in [&a, &b] {
            assert_eq!(
                session.connection(0).map(|conn| conn.state),
                Some(NetState::PreBattle)
            );
            session.announce_input_delay();
            session.flush_packet_queues(&mut |_| {});
        }
        poll_setup(&a);
        poll_setup(&b);
        let mut setup_wait = || {
            poll_setup(&b);
            assert!(b.negotiate_ready_connections(
                true,
                NetState::InterBattle,
                &mut test_driver(&mut no_notice, &mut no_wait),
            ));
        };
        assert!(a.negotiate_ready_connections(
            true,
            NetState::InterBattle,
            &mut test_driver(&mut no_notice, &mut setup_wait),
        ));
        let (left, right) = (a.battle_net(), b.battle_net());
        left.begin();
        right.begin();
        select_ships(left.as_ref(), right.as_ref());
        agree_ready(left.as_ref(), right.as_ref(), NetState::InBattle);
        exchange_lockstep(left.as_ref(), right.as_ref(), delay, salt);
        end_round(left.as_ref(), right.as_ref());
        agree_ready(left.as_ref(), right.as_ref(), NetState::InSetup);
        left.finish();
        right.finish();
        assert_eq!(
            [&a, &b].map(|session| session.connection(0).and_then(|conn| conn.socket)),
            sockets
        );
    }
}

#[test]
#[serial_test::serial]
fn live_frame_flushes_little_endian_crc_as_big_endian_words_before_input_poll() {
    use crate::battle::battle_native::engine::lockstep_input;
    use crate::supermelee::native::protocol::Driver as SceneDriver;
    use uqm_engine::{
        battle::{Battle, Cx},
        observe::Io,
        observe_port::Unobserved,
    };

    let (_session, net, mut remote, peer) = connected_in(NetState::InBattle, true);
    for _ in 0..0x0102 {
        net.advance_frame();
    }
    // Independent CRC-32 vector for seed bytes 78 56 34 12. Ping is already
    // waiting at the input poll; its reply must follow this checksum on the wire.
    let checksum = [0, 12, 0, 15, 0, 0, 1, 2, 0xaf, 0x6d, 0x87, 0xd2];
    let incoming = [
        Packet::Ping(0).encode(),
        checksum.to_vec(),
        Packet::BattleInput(17).encode(),
    ]
    .concat();
    assert_eq!(remote.send(peer, &incoming).unwrap(), incoming.len());

    let mut game = uqm_engine::Game::new();
    game.world.random.reseed(0x1234_5678);
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut observer = Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    lockstep_input(&mut SceneDriver::battle(&mut cx, &mut io), net.as_ref());

    let mut bytes = [0; 32];
    let count = remote.recv(peer, &mut bytes).unwrap();
    assert_eq!(
        &bytes[..count],
        [checksum.to_vec(), Packet::Ack(0).encode()].concat()
    );
    assert_eq!(cx.world.random.seed(), 0x1234_5678);
    let activity = cx.world.activity_control();
    assert_eq!(
        net.remote_input(0, &activity, &mut SceneDriver::battle(&mut cx, &mut io)),
        17
    );
}

#[test]
#[serial_test::serial]
fn checksum_window_discards_far_frames_that_alias_the_current_slot() {
    let (_session, net, mut remote, peer) = connected_in(NetState::InBattle, true);
    let mut receive = no_notice;
    let mut wait = no_wait;
    let mut driver = test_driver(&mut receive, &mut wait);
    let checksum = 0xabcd;
    for _ in 0..4 {
        net.advance_frame();
    }
    net.send_checksum(checksum, &mut driver);
    let wire = [(4, checksum), (2, 1), (6, 2)]
        .map(|(frame, checksum)| Packet::Checksum { frame, checksum }.encode())
        .concat();
    assert_eq!(remote.send(peer, &wire).unwrap(), wire.len());
    net.poll(&mut driver);
    assert!(net.verify_delayed_checksum());
    let wrong = Packet::Checksum {
        frame: 4,
        checksum: 3,
    }
    .encode();
    assert_eq!(remote.send(peer, &wrong).unwrap(), wrong.len());
    net.poll(&mut driver);
    assert!(!net.verify_delayed_checksum());
}
