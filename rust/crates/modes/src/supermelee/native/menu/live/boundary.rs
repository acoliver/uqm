//! Typed access to engine owners shared with the melee menu.
use super::*;
use uqm_engine::battle::net::NetState;
#[derive(Clone, Copy)]
pub(super) struct ConnectionView {
    pub player: usize,
    pub state: NetState,
    pub connected: bool,
    pub server: bool,
    pub discriminant: bool,
}
pub(super) fn connection(state: &MeleeSession, player: usize) -> Option<ConnectionView> {
    state.netplay.connection(player).map(|conn| ConnectionView {
        player,
        state: conn.state,
        connected: conn.flags.connected,
        server: conn.options.server,
        discriminant: conn.flags.discriminant,
    })
}
pub(super) fn net_connection_is_connected(conn: Option<ConnectionView>) -> bool {
    conn.is_some_and(|conn| conn.connected)
}
pub(super) fn is_server(conn: Option<ConnectionView>) -> bool {
    conn.is_some_and(|conn| conn.server)
}
pub(super) fn netplay_notify_seed_random(
    state: &MeleeSession,
    conn: Option<ConnectionView>,
    seed: u32,
) {
    state.netplay.notify_seed(
        conn.unwrap_or_else(|| panic!("seed connection")).player,
        seed,
    );
}
pub(super) fn close_player_network_connection(
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    player: u16,
) {
    let session = state.netplay.clone();
    session.close_player_network_connection(player, &mut |event| {
        changes::apply_protocol_event(state, cx, io, event)
    });
}
pub(super) fn open_player_network_connection(
    player: u16,
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) -> Option<ConnectionView> {
    let session = state.netplay.clone();
    if session.open_player_network_connection(player, &mut |event| {
        changes::apply_protocol_event(state, cx, io, event)
    }) {
        connection(state, player as usize)
    } else {
        None
    }
}
pub(crate) fn poll_menu(
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    timeout: u32,
) {
    let session = state.netplay.clone();
    let renderer = cx.kernel.renderer.clone();
    session.net_input_with(&renderer, timeout, &mut |event| {
        changes::apply_protocol_event(state, cx, io, event)
    });
}
pub(super) fn flush_menu(
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) {
    let session = state.netplay.clone();
    session.flush_packet_queues(&mut |event| changes::apply_protocol_event(state, cx, io, event));
}
