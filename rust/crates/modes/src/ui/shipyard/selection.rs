//! Shipyard selection highlights and input mode feedback.

use crate::ui::shipyard_layout::{
    escort_ship_rect, HANGAR_DY, HANGAR_SHIPS_ROW, HANGAR_X_COORDS, HANGAR_Y, SHIP_WIN_HEIGHT,
    SHIP_WIN_WIDTH,
};
use crate::ui::sis::{highlight_rect, set_menu_flash};
use uqm_engine::graphics::{
    context::ContextLease, geometry::Extent, geometry::Point, geometry::Rect,
};
use uqm_engine::input::InputSession;

#[derive(Clone, Copy)]
pub(in crate::ui) enum ModifyMode {
    Navigate,
    AddEscort,
    EditCrew,
    Exit,
}

pub(super) const SOUND_UP: u16 = 1 << 0;
pub(super) const SOUND_DOWN: u16 = 1 << 1;
pub(super) const SOUND_ARROWS: u16 = 0x0f;
pub(super) const SOUND_SELECT: u16 = 1 << 4;
pub(super) const SOUND_CANCEL: u16 = 1 << 5;

pub(super) fn dms_flash_flag_ship(cx: &mut uqm_engine::battle::Cx<'_>) {
    let r = Rect {
        corner: Point { x: 0, y: 0 },
        extent: Extent {
            width: (cx.screen_dimensions().0
                - uqm_engine::math::battle_types::STATUS_WIDTH
                - i32::from(crate::starbase::ids::SAFE_X) * 2
                - 14) as i16,
            height: 61,
        },
    };
    highlight_rect(cx.kernel, &space(cx), r);
}

/// The shipyard's ship windows are placed in the space context.
fn space(cx: &uqm_engine::battle::Cx<'_>) -> ContextLease {
    ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context)
}

pub(super) fn dms_flash_escort_ship(cx: &mut uqm_engine::battle::Cx<'_>, slot: u8) {
    highlight_rect(cx.kernel, &space(cx), escort_ship_rect(slot));
}

pub(super) fn dms_flash_flag_ship_crew_count(cx: &mut uqm_engine::battle::Cx<'_>) {
    let status = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
    highlight_rect(cx.kernel, &status, crate::ui::sis::gauges::gauge_rect(true));
}

pub(super) fn dms_flash_escort_ship_crew_count(cx: &mut uqm_engine::battle::Cx<'_>, slot: u8) {
    let row = slot / HANGAR_SHIPS_ROW;
    let col = slot % HANGAR_SHIPS_ROW;
    let r = Rect {
        corner: Point {
            x: HANGAR_X_COORDS[col as usize],
            y: HANGAR_Y + HANGAR_DY * row as i16 + SHIP_WIN_HEIGHT - 6,
        },
        extent: Extent {
            width: SHIP_WIN_WIDTH,
            height: 5,
        },
    };
    highlight_rect(cx.kernel, &space(cx), r);
}

pub(super) fn dms_flash_active_ship(cx: &mut uqm_engine::battle::Cx<'_>, state: u8) {
    if state >> 4 != 0 {
        dms_flash_flag_ship(cx);
    } else {
        dms_flash_escort_ship(cx, state);
    }
}

pub(in crate::ui) fn dms_set_mode(
    cx: &mut uqm_engine::battle::Cx<'_>,
    input: &InputSession,
    state: u8,
    mode: ModifyMode,
) {
    match mode {
        ModifyMode::Navigate => {
            input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
            dms_flash_active_ship(cx, state);
        }
        ModifyMode::AddEscort => {
            input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
            set_menu_flash(cx.kernel, cx.screen_dimensions(), true);
        }
        ModifyMode::EditCrew => {
            input.set_menu_sounds(SOUND_UP | SOUND_DOWN, SOUND_SELECT | SOUND_CANCEL);
            if state >> 4 != 0 {
                dms_flash_flag_ship_crew_count(cx);
            } else {
                dms_flash_escort_ship_crew_count(cx, state);
            }
        }
        ModifyMode::Exit => {
            input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
            set_menu_flash(cx.kernel, cx.screen_dimensions(), false);
        }
    }
}
