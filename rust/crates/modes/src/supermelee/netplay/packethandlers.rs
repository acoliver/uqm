//! Typed protocol transitions. UI effects are delivered before decoding the next packet.
use super::{
    netconnection::{Effect, NetConnection, Rejected},
    packet::Packet,
    session::SessionCore,
};
use crate::supermelee::types::{FleetSlot, MeleeShip, MAX_TEAM_CHARS};
use std::ffi::CString;
use uqm_engine::battle::net::NetState;

pub(super) fn handle(
    session: &SessionCore,
    conn: &mut NetConnection,
    packet: &Packet,
) -> (Vec<Effect>, Result<(), Rejected>) {
    let mut effects = Vec::new();
    let result = handle_packet(session, conn, packet, &mut effects);
    (effects, result)
}
fn battle_active(state: NetState) -> bool {
    matches!(
        state,
        NetState::InBattle | NetState::EndingBattle | NetState::EndingBattle2
    )
}
fn allowed(conn: &NetConnection, packet: &Packet) -> bool {
    match packet {
        Packet::Init { .. } => conn.state == NetState::Init && !conn.remote_is_ready(),
        Packet::Ping(_) | Packet::Ack(_) => !matches!(
            conn.state,
            NetState::Unconnected | NetState::Connecting | NetState::Init
        ),
        Packet::Ready => super::ready::meaningful(conn.state) && !conn.remote_is_ready(),
        Packet::Fleet { .. } | Packet::TeamName { .. } => conn.state == NetState::InSetup,
        // The setup owner validates and advances these together.
        Packet::Handshake0
        | Packet::Handshake1
        | Packet::HandshakeCancel
        | Packet::HandshakeCancelAck => true,
        Packet::SeedRandom(_) => conn.state == NetState::PreBattle && !conn.flags.discriminant,
        Packet::InputDelay(_) => conn.state == NetState::PreBattle,
        Packet::SelectShip(_) => conn.state == NetState::SelectShip,
        Packet::BattleInput(_) | Packet::Checksum { .. } => battle_active(conn.state),
        Packet::FrameCount(_) => conn.state == NetState::EndingBattle,
        Packet::Abort(_) => true,
        Packet::Reset(_) => !conn.remote_reset_pending(),
    }
}
fn handle_packet(
    session: &SessionCore,
    conn: &mut NetConnection,
    packet: &Packet,
    effects: &mut Vec<Effect>,
) -> Result<(), Rejected> {
    if !matches!(
        packet,
        Packet::Ping(_) | Packet::Ack(_) | Packet::Abort(_) | Packet::Reset(_)
    ) {
        if conn.local_reset_pending() {
            return Ok(());
        }
        if conn.remote_reset_pending() {
            return Err(Rejected);
        }
    }
    let accepted = match packet {
        Packet::Handshake0
        | Packet::Handshake1
        | Packet::HandshakeCancel
        | Packet::HandshakeCancelAck => conn.receive_confirmation(packet).is_ok(),
        _ => allowed(conn, packet),
    };
    if !accepted {
        log::error!(
            "Packet of type {} received from wrong state {:?}",
            packet.kind(),
            conn.state
        );
        return Err(Rejected);
    }
    dispatch_allowed(session, conn, packet, effects)
}

fn dispatch_allowed(
    session: &SessionCore,
    conn: &mut NetConnection,
    packet: &Packet,
    effects: &mut Vec<Effect>,
) -> Result<(), Rejected> {
    match packet {
        Packet::Init { protocol, version } => return handle_init(conn, protocol, version, effects),
        Packet::Ping(id) => conn.queue(Packet::Ack(u32::from_ne_bytes(id.to_be_bytes()))),
        Packet::Ready => effects.extend(conn.remote_ready()),
        Packet::Fleet { side, ships } => return handle_fleet(conn, *side, ships, effects),
        Packet::TeamName { side, name } => handle_team_name(conn, *side, name, effects),
        Packet::Ack(_)
        | Packet::Handshake0
        | Packet::Handshake1
        | Packet::HandshakeCancel
        | Packet::HandshakeCancelAck => {}
        Packet::SeedRandom(seed) => effects.push(Effect::Seed(*seed)),
        Packet::InputDelay(delay) => {
            if *delay > 35 {
                return Err(Rejected);
            }
            conn.flags.input_delay = *delay as usize;
        }
        Packet::SelectShip(_)
        | Packet::BattleInput(_)
        | Packet::FrameCount(_)
        | Packet::Checksum { .. } => {
            return handle_match_packet(session, conn, packet, effects);
        }
        Packet::Abort(reason) => {
            effects.push(Effect::Abort(
                u16::from_ne_bytes(reason.to_be_bytes()) as u32
            ));
            return Err(Rejected);
        }
        Packet::Reset(reason) => effects.extend(conn.remote_reset(u32::from(*reason))),
    }
    Ok(())
}

fn handle_match_packet(
    session: &SessionCore,
    conn: &mut NetConnection,
    packet: &Packet,
    effects: &mut Vec<Effect>,
) -> Result<(), Rejected> {
    let run = session.running().ok_or(Rejected)?;
    match packet {
        Packet::SelectShip(choice) => {
            run.select_remote(conn.player, *choice)?;
            effects.push(Effect::ShipSelected);
        }
        Packet::BattleInput(input) => run.receive_input(conn.player, *input)?,
        Packet::FrameCount(frame) => {
            run.record_end_frame(conn.player, *frame);
            effects.extend(conn.remote_ready());
        }
        Packet::Checksum { frame, checksum } => {
            run.receive_checksum(conn.player, *frame, *checksum)
        }
        _ => unreachable!("not a match packet"),
    }
    Ok(())
}
fn local_side(conn: &NetConnection, side: u8) -> u16 {
    if side == 0 {
        conn.player as u16
    } else {
        (1 - conn.player) as u16
    }
}
fn cancel_confirmation(conn: &mut NetConnection, effects: &mut Vec<Effect>) {
    if conn.cancel_confirmation() {
        effects.push(Effect::ConfirmationCancelled);
    }
}

fn handle_init(
    conn: &mut NetConnection,
    protocol: &[u8; 2],
    version: &[u8; 3],
    effects: &mut Vec<Effect>,
) -> Result<(), Rejected> {
    if *protocol != super::PROTOCOL_VERSION || *version < super::MIN_UQM_VERSION {
        conn.queue(Packet::Abort(super::ABORT_VERSION_MISMATCH as u16));
        effects.push(Effect::Abort(super::ABORT_VERSION_MISMATCH));
        return Err(Rejected);
    }
    effects.extend(conn.remote_ready());
    Ok(())
}

fn handle_fleet(
    conn: &mut NetConnection,
    side: u8,
    ships: &[(u8, u8)],
    effects: &mut Vec<Effect>,
) -> Result<(), Rejected> {
    cancel_confirmation(conn, effects);
    let side = local_side(conn, side);
    for &(index, ship) in ships {
        let slot = FleetSlot::new(usize::from(index)).ok_or(Rejected)?;
        let ship = MeleeShip::from_u8(ship)
            .filter(|ship| ship.is_valid())
            .ok_or(Rejected)?;
        effects.push(Effect::Ship { side, slot, ship });
    }
    Ok(())
}

fn handle_team_name(conn: &mut NetConnection, side: u8, name: &[u8], effects: &mut Vec<Effect>) {
    cancel_confirmation(conn, effects);
    effects.push(Effect::TeamName {
        side: local_side(conn, side),
        name: CString::new(
            name.iter()
                .copied()
                .take(MAX_TEAM_CHARS)
                .take_while(|&byte| byte != 0)
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| panic!("name prefix without NUL")),
    });
}
