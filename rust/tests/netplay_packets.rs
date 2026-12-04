//! Production TCP adapter coverage for the retained melee session.
#![forbid(unsafe_code)]
use uqm_engine::battle::net::NetState;
use uqm_modes::supermelee::netplay::{netconnection::PeerOptions, Effect, Event, NetplaySession};
use uqm_platform::net::NativeNet;

#[test]
#[serial_test::serial]
fn production_tcp_connections_confirm_and_disconnect() {
    let mut session = NetplaySession::with_net(NativeNet::default());
    session.options_mut().peer[0].port = "0".into();
    assert!(session.open_player_network_connection(0, &mut |_| panic!("listener error")));
    let socket = session.connection(0).unwrap().socket.unwrap();
    let port = session.local_port(socket).unwrap();
    session.options_mut().peer[1] = PeerOptions {
        server: false,
        host: "127.0.0.1".into(),
        port: port.to_string(),
    };
    assert!(session.open_player_network_connection(1, &mut |_| panic!("client error")));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut events = Vec::new();
    while (0..2).any(|side| session.connection(side).unwrap().state != NetState::InSetup) {
        assert!(std::time::Instant::now() < deadline);
        session.net_input_with(
            &uqm_engine::graphics::renderer::Renderer::new(),
            20,
            &mut |event| {
                if event.effect == Effect::ResetSentTeams {
                    let conn = session.connection(event.player).unwrap();
                    assert_eq!(conn.state, NetState::Init);
                    assert!(conn.queue.is_empty());
                    assert!(conn.ready_action().is_none());
                }
                events.push(event);
            },
        );
    }
    assert!(session.connection(0).unwrap().flags.discriminant);
    assert!(!session.connection(1).unwrap().flags.discriminant);
    for side in 0..2 {
        assert_eq!(
            events
                .iter()
                .filter(|event| event.player == side)
                .map(|event| &event.effect)
                .collect::<Vec<_>>(),
            [
                &Effect::ResetSentTeams,
                &Effect::Connected,
                &Effect::Bootstrap
            ]
        );
    }
    session.confirm_connections();
    while (0..2).any(|side| session.connection(side).unwrap().state != NetState::PreBattle) {
        assert!(std::time::Instant::now() < deadline);
        session.net_input_with(
            &uqm_engine::graphics::renderer::Renderer::new(),
            20,
            &mut |_| {},
        );
    }
    session.close_player_with(0, &mut |event| assert_eq!(event.effect, Effect::Closed));
    loop {
        assert!(std::time::Instant::now() < deadline);
        session.net_input_with(
            &uqm_engine::graphics::renderer::Renderer::new(),
            20,
            &mut |event| assert_eq!(event.effect, Effect::Closed),
        );
        if session.connection(1).unwrap().flags.disconnected {
            break;
        }
    }
    session.close_player_with(1, &mut |_| panic!("duplicate close"));
}
#[test]
fn immediate_open_failure_does_not_retain_a_connection() {
    let mut session = NetplaySession::with_net(NativeNet::default());
    session.options_mut().peer[0].port = "invalid service with spaces".into();
    let mut events = Vec::<Event>::new();
    assert!(!session.open_player_network_connection(0, &mut |event| {
        events.push(event);
    }));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].effect, Effect::Error);
    assert!(session.connection(0).is_none());
}
