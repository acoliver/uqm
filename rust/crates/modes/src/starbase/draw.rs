//! Starbase animation and flagship piece drawing.

use super::gfx::{Align, ContextId, FontId, FrameId, Gfx, Point, Rect, Rgba, Stamp, TextDraw};
use super::ids::{
    DRIVE_SIDE, DRIVE_TOP, EMPTY_SLOT, FUSION_THRUSTER, JET_SIDE, JET_TOP, LANDER_WIDTH, LANDER_X,
    LANDER_Y, MODULE_SIDE, MODULE_TOP, NUM_MODULES, NUM_MODULE_SLOTS, SAFE_X, SAFE_Y,
    SHIP_PIECE_OFFSET, STARBASE_STRING_BASE, TURNING_JETS,
};
use super::starbase_menu::StarbaseState;
use uqm_engine::time::counter_abi::ONE_SECOND;

const HIGHLIGHT_YELLOW: Rgba = Rgba::rgb15(0x1F, 0x1F, 0x0A);
const MENU_BACKDROP: Rgba = Rgba::rgb15(0x0A, 0x0A, 0x0A);

/// `BATTLE_FRAME_RATE` (`battle.h`): `ONE_SECOND / 24`.
const BATTLE_FRAME_RATE: u32 = ONE_SECOND / 24;

const fn text_at(x: i32, y: i32, align: Align, text: String) -> TextDraw {
    TextDraw {
        baseline: Point {
            x: x as i16,
            y: y as i16,
        },
        align,
        text,
    }
}

/// `DrawBaseStateStrings`. `old` of `None` is the C `(STARBASE_STATE)~0`
/// of the first draw: every entry but the highlighted one is drawn, and the
/// loop leaves the old state at `DEPART_BASE`, which is then drawn too.
pub fn draw_base_state_strings<G: Gfx + ?Sized>(
    g: &G,
    old: Option<StarbaseState>,
    new: StarbaseState,
) {
    g.set_context(ContextId::Screen);
    g.set_font(FontId::StarCon);
    g.set_fg_color(Rgba::BLACK);

    let x = 73 - 4 + i32::from(SAFE_X);
    let row_y = |state: StarbaseState| {
        106 + 28 + (i32::from(SAFE_Y) + 4) + (23 - 4) * i32::from(state as u8)
    };
    let string =
        |state: StarbaseState| g.game_string(STARBASE_STRING_BASE + 1 + i32::from(state as u8));

    let old = match old {
        Some(state) => state,
        None => {
            for state in [
                StarbaseState::TalkCommander,
                StarbaseState::OutfitStarship,
                StarbaseState::Shipyard,
            ] {
                if state != new {
                    g.draw_text(&text_at(x, row_y(state), Align::Center, string(state)));
                }
            }
            StarbaseState::DepartBase
        }
    };

    g.draw_text(&text_at(x, row_y(old), Align::Center, string(old)));
    g.set_fg_color(HIGHLIGHT_YELLOW);
    g.draw_text(&text_at(x, row_y(new), Align::Center, string(new)));
}

/// The animation state `rotateStarbase` keeps in function statics and in
/// `MENU_STATE.flash_frame0`/`flash_rect0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StarbaseAnimation {
    next_time: u32,
    frame: FrameId,
    origin: Point,
}

/// `rotateStarbase`. `setup_frame` is the `AniFrame` argument of the first
/// call.
pub fn rotate_starbase<G: Gfx + ?Sized>(
    g: &G,
    animation: &mut StarbaseAnimation,
    setup_frame: Option<FrameId>,
    now: u32,
) {
    if let Some(frame) = setup_frame {
        animation.frame = frame;
        animation.origin = Point {
            x: SAFE_X,
            y: SAFE_Y + 4,
        };
    }

    if now >= animation.next_time || setup_frame.is_some() {
        animation.next_time = now.wrapping_add(ONE_SECOND / 20);

        g.draw_stamp(Stamp {
            origin: animation.origin,
            frame: animation.frame,
        });

        let mut next = g.inc_frame(animation.frame);
        if g.frame_index(next) == 0 {
            next = g.inc_frame(next);
        }
        animation.frame = next;
    }
}

fn piece_slot(slots: &[u8], index: usize) -> u16 {
    u16::from(slots[index])
}

fn fill(g: &(impl Gfx + ?Sized), corner: Point, width: i32, height: i32) {
    g.fill_rect(Rect {
        corner,
        width: width as i16,
        height: height as i16,
    });
}

fn shifted(point: Point, dx: i32, dy: i32) -> Point {
    Point {
        x: (i32::from(point.x) + dx) as i16,
        y: (i32::from(point.y) + dy) as i16,
    }
}

/// `DrawShipPiece`.
pub fn draw_ship_piece<G: Gfx + ?Sized>(
    g: &G,
    module_slots: &[u8; 16],
    module_frame: FrameId,
    which_piece: u16,
    which_slot: u16,
    blueprint: bool,
) {
    let offset = i32::from(SHIP_PIECE_OFFSET);
    let slot = usize::from(which_slot);
    let last_slot = NUM_MODULE_SLOTS - 1;
    let mut piece = which_piece;
    let mut repair: i32 = 0;

    let (side_origin, top_origin) = if piece == FUSION_THRUSTER || piece == EMPTY_SLOT {
        (DRIVE_SIDE, DRIVE_TOP)
    } else if piece == TURNING_JETS || piece == EMPTY_SLOT + 1 {
        (JET_SIDE, JET_TOP)
    } else {
        if piece < EMPTY_SLOT + 2 {
            repair = 1;
            if piece < EMPTY_SLOT && (slot == 0 || piece_slot(module_slots, slot - 1) < EMPTY_SLOT)
            {
                repair += 1;
            }
        } else if !blueprint {
            if slot == 0 || slot >= NUM_MODULE_SLOTS - 3 {
                piece += 1;
            }
            if slot < last_slot && piece_slot(module_slots, slot + 1) < EMPTY_SLOT {
                repair = -1;
                if piece == EMPTY_SLOT + 3 || slot + 1 == NUM_MODULE_SLOTS - 3 {
                    repair -= 1;
                }
            }
        }
        (MODULE_SIDE, MODULE_TOP)
    };

    let slot_shift = i32::from(which_slot) * offset;
    let side_origin = shifted(side_origin, slot_shift, 0);
    let mut side_frame: FrameId = 0;
    let mut old_color: Option<Rgba> = None;

    // Frames per module: NUM_MODULES - 1 + 6 is the offset between a top view
    // and its side view.
    let side_view_offset = (i32::from(NUM_MODULES) - 1) + 6;

    if repair < 0 {
        let index =
            ((i32::from(NUM_MODULES) - 1) + (6 - 2)) + (i32::from(NUM_MODULES) + 6) - (repair + 1);
        side_frame = g.abs_frame(module_frame, index as u16);
        g.draw_stamp(Stamp {
            origin: side_origin,
            frame: side_frame,
        });
    } else if repair != 0 {
        old_color = Some(g.set_fg_color(Rgba::BLACK));
        fill(g, side_origin, offset, 1);
        fill(g, shifted(side_origin, 0, 23 - 1), offset, 1);

        if repair == 2 {
            fill(g, side_origin, 1, 8);
            fill(g, shifted(side_origin, 0, 15), 1, 8);
        }
        if slot < last_slot {
            fill(g, shifted(side_origin, offset, 0), 1, 8);
            fill(g, shifted(side_origin, offset, 15), 1, 8);
        }
    }

    if blueprint {
        if repair != 0 {
            if let Some(color) = old_color {
                g.set_fg_color(color);
            }
        }
        side_frame = g.abs_frame(module_frame, piece - 1);
        g.draw_filled_stamp(Stamp {
            origin: side_origin,
            frame: side_frame,
        });
        return;
    }

    let top_origin = shifted(top_origin, slot_shift, 0);
    if repair < 0 {
        let top_frame = g.rel_frame(side_frame, -(side_view_offset as i16));
        g.draw_stamp(Stamp {
            origin: top_origin,
            frame: top_frame,
        });
    } else if repair != 0 {
        fill(g, top_origin, offset, 1);
        fill(g, shifted(top_origin, 0, 32 - 1), offset, 1);

        if repair == 2 {
            fill(g, top_origin, 1, 12);
            fill(g, shifted(top_origin, 0, 20), 1, 12);
        }
        repair = i32::from(slot < last_slot);
        if repair != 0 {
            fill(g, shifted(top_origin, offset, 0), 1, 12);
            fill(g, shifted(top_origin, offset, 20), 1, 12);
        }
    }

    let top_frame = g.abs_frame(module_frame, piece);
    g.draw_stamp(Stamp {
        origin: top_origin,
        frame: top_frame,
    });
    let side_frame = g.rel_frame(top_frame, side_view_offset as i16);
    g.draw_stamp(Stamp {
        origin: side_origin,
        frame: side_frame,
    });

    if which_slot == 1 && piece == EMPTY_SLOT + 2 {
        let frame = g.abs_frame(module_frame, NUM_MODULES + 5);
        g.draw_stamp(Stamp {
            origin: shifted(top_origin, -offset, 0),
            frame,
        });
        let frame = g.rel_frame(frame, side_view_offset as i16);
        g.draw_stamp(Stamp {
            origin: shifted(side_origin, -offset, 0),
            frame,
        });
    }

    if repair != 0 {
        let next_slot = slot + 1;
        let mut next_piece = piece_slot(module_slots, next_slot);
        if next_piece == EMPTY_SLOT + 2 && next_slot >= NUM_MODULE_SLOTS - 3 {
            next_piece += 1;
        }
        let top_frame = g.abs_frame(module_frame, next_piece);
        g.draw_stamp(Stamp {
            origin: shifted(top_origin, offset, 0),
            frame: top_frame,
        });
        let side_frame = g.rel_frame(top_frame, side_view_offset as i16);
        g.draw_stamp(Stamp {
            origin: shifted(side_origin, offset, 0),
            frame: side_frame,
        });
    }
}
