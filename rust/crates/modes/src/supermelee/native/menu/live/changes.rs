//! Present setup edits and deliver the peer effects the menu owns.
use super::*;
use crate::starbase::ids::NETMELEE_STRING_BASE;
use crate::supermelee::{
    session::EditSource,
    types::{FleetSlot, MeleeShip, NUM_MELEE_COLUMNS, NUM_MELEE_ROWS},
};

pub(super) fn view_name(cx: &mut uqm_engine::battle::Cx<'_>, state: &mut MeleeSession, side: u16) {
    if state.melee_started == 0 {
        name(cx, state, side, 4, None);
    }
}
pub(super) fn edit_ship(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &mut MeleeSession,
    source: EditSource,
    side: u16,
    slot: FleetSlot,
    ship: MeleeShip,
) {
    let side_index = usize::from(side);
    let edit = state.edit_ship(source, side_index, slot, ship);
    if edit.changed {
        if state.melee_started == 0 {
            if ship == MeleeShip::MeleeNone {
                let r = slot_rect(
                    side,
                    (slot.index() / NUM_MELEE_COLUMNS) as u16,
                    (slot.index() % NUM_MELEE_COLUMNS) as u16,
                );
                repair_frame(cx, state, &r);
            } else {
                ship_box(state, side, slot.index(), u32::from(ship as u8), false);
            }
            worth(cx, state, side, 4);
        }
        if state.melee_option == 10
            && state.side == side
            && FleetSlot::from_grid(state.row, state.col) == Some(slot)
        {
            state.current_ship = u32::from(ship as u8);
            draw_ship_strings(cx, state, state.current_ship);
        }
    }
    if edit.send {
        state.netplay.notify_ship(
            side_index,
            slot,
            state.melee_setup.teams[side_index].ships[slot.index()],
        );
    }
}

pub(super) fn edit_name(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &mut MeleeSession,
    source: EditSource,
    side: u16,
    value: &std::ffi::CStr,
) -> bool {
    let side_index = usize::from(side);
    let edit = state.edit_name(source, side_index, value);
    if edit.changed
        && (usize::from(state.row) != NUM_MELEE_ROWS
            || state.side != side
            || state.cur_index == u16::MAX)
    {
        view_name(cx, state, side);
    }
    if edit.send {
        state
            .netplay
            .notify_name(side_index, state.melee_setup.teams[side_index].c_name());
    }
    edit.changed
}

/// Keep ship redraws and notifications in slot order, then update the name.
pub(crate) fn load_team(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &mut MeleeSession,
    side: u16,
    team: &crate::supermelee::setup::team::MeleeTeam,
) {
    for (slot, ship) in FleetSlot::all().zip(team.ships) {
        edit_ship(cx, state, EditSource::Local, side, slot, ship);
    }
    edit_name(cx, state, EditSource::Local, side, team.c_name());
}

fn confirmation_cancelled(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &mut MeleeSession,
    side: u16,
) {
    status_game(
        cx,
        state,
        NETMELEE_STRING_BASE as usize + if side == 0 { 16 } else { 17 },
    );
    if state.phase == crate::supermelee::session::MenuPhase::Confirm {
        state.phase = crate::supermelee::session::MenuPhase::Menu;
    }
}
pub(super) fn with_protocol_driver<R>(
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    action: impl FnOnce(&mut dyn uqm_engine::battle::net::ProtocolDriver) -> R,
) -> R {
    let mut notices =
        |cx: &mut uqm_engine::battle::Cx<'_>, io: &mut uqm_engine::observe::Io<'_>, notice| {
            crate::supermelee::native::protocol::feedback(cx, io, notice, |cx, message| {
                status(cx, state, message);
            });
        };
    action(&mut crate::supermelee::native::protocol::Driver::new(
        cx,
        io,
        &mut notices,
    ))
}

pub(crate) fn apply_protocol_event(
    state: &mut MeleeSession,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    event: crate::supermelee::netplay::Event,
) {
    use crate::supermelee::netplay::Effect;
    match event.effect {
        Effect::ResetSentTeams => state.melee_setup.reset_sent(),
        Effect::Bootstrap => {
            state.bootstrap_team(event.player);
            flush_menu(state, cx, io);
        }
        Effect::ConfirmationCancelled => {
            confirmation_cancelled(cx, state, event.player as u16);
        }
        Effect::Ship { side, slot, ship } => {
            edit_ship(cx, state, EditSource::Peer(event.player), side, slot, ship);
        }
        Effect::TeamName { side, name } => {
            edit_name(cx, state, EditSource::Peer(event.player), side, &name);
        }
        Effect::Seed(seed) => {
            cx.world.random.reseed(seed);
        }
        _ => {
            let session = state.netplay.clone();
            with_protocol_driver(state, cx, io, |driver| session.effect(event, driver));
        }
    }
}
