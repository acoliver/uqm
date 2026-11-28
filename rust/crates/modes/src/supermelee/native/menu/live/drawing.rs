//! Super Melee menu rendering and selection feedback.
use super::*;
use crate::starbase::ids::{
    NETMELEE_STRING_BASE, SAFE_X, SAFE_Y, SHIP_INFO_HEIGHT, STATUS_WIDTH, TINY_TEXT_HEIGHT,
};
use uqm_engine::battle::net::NetState;
use uqm_engine::graphics::{
    geometry::Color, geometry::Extent, geometry::Point, geometry::Rect, geometry::TextAlign,
};

pub(super) fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: (r << 3) | (r >> 2),
        g: (g << 3) | (g >> 2),
        b: (b << 3) | (b >> 2),
        a: 255,
    }
}
pub(crate) fn draw_melee_icon(state: &MeleeSession, index: u16) {
    state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"))
        .draw_stamp(
            &state.menu_frames().context_frame(usize::from(index)),
            uqm_engine::graphics::geometry::Point { x: 0, y: 0 },
        );
}
pub(super) fn slot_rect(side: u16, row: u16, col: u16) -> Rect {
    let (x, y, width, height) = super::super::rules::slot_bounds(side, row, col);
    Rect {
        corner: Point { x, y },
        extent: Extent { width, height },
    }
}
pub(super) fn ship_box(state: &MeleeSession, side: u16, index: usize, ship: u32, highlight: bool) {
    let r = slot_rect(side, (index / 7) as u16, (index % 7) as u16);
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    let (light, dark, inside) = if highlight {
        (rgb(7, 0, 12), rgb(12, 0, 20), rgb(10, 0, 17))
    } else {
        (rgb(0, 0, 9), rgb(0, 0, 14), rgb(0, 0, 12))
    };
    context.draw_batch(|| {
        crate::ui::util::box_rectangles(
            r,
            1,
            light,
            dark,
            (ship != 255).then_some(inside),
            |color, rect| context.fill_rectangle(color, rect),
        );
        if ship != 255 {
            let frame = state
                .catalog
                .get(ship as usize)
                .map_or(uqm_engine::graphics::drawable::FrameId::NULL, |ship| {
                    ship.melee_icon.raw()
                });
            let icon = uqm_engine::graphics::drawable::ContextFrame::retain(frame);
            context.draw_stamp(
                &icon,
                Point {
                    x: r.corner.x + (r.extent.width >> 1),
                    y: r.corner.y + (r.extent.height >> 1),
                },
            );
        }
    });
}
pub(super) fn controls(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    side: usize,
    highlight: bool,
) {
    let control = cx.kernel.player_control[side];
    let icon = if control & NETWORK_CONTROL != 0 {
        31 + u16::from(highlight) + 2 * (1 - side as u16)
    } else {
        let rating = if control & HUMAN_CONTROL != 0 {
            0
        } else {
            match control & (16 | 32 | 64) {
                16 => 1,
                32 => 2,
                64 => 3,
                _ => 0,
            }
        };
        1 + 8 * (1 - side as u16) + 4 * u16::from(highlight) + rating
    };
    draw_melee_icon(state, icon);
}
pub(super) fn teams(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession) {
    for side in [0usize, 1] {
        controls(cx, state, side, false);
        for index in 0..14 {
            ship_box(
                state,
                side as u16,
                index,
                state.melee_setup.teams[side].ships[index] as u32,
                false,
            );
        }
        name(cx, state, side as u16, 0, None);
        worth(cx, state, side as u16, 0);
    }
}
/// Call on the graphics thread with loaded melee resources. Pointer arguments
/// must be valid for the call, and player, row, column and ship indices must be in range.
pub fn repair_frame(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession, rect: &Rect) {
    let mut r = *rect;
    r.corner.x += SAFE_X;
    r.corner.y += SAFE_Y;
    if r.corner.y & 1 != 0 {
        r.corner.y -= 1;
        r.extent.height += 1;
    }
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    context.with_clip(r, || {
        context.with_origin(
            Point {
                x: -r.corner.x + SAFE_X,
                y: -r.corner.y + SAFE_Y,
            },
            || {
                context.draw_batch(|| {
                    draw_melee_icon(state, 0);
                    draw_melee_icon(state, 35);
                    draw_melee_icon(state, 37);
                    draw_melee_icon(state, 26);
                    teams(cx, state);
                    if state.melee_option == 11 {
                        crate::supermelee::native::build_picker::live::draw_pick_frame(cx, state);
                    }
                })
            },
        )
    });
}
pub(super) fn redraw(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession) {
    let extent = state
        .menu_target
        .as_ref()
        .unwrap_or_else(|| panic!("menu target not admitted"))
        .rect()
        .extent;
    let r = Rect {
        corner: Point { x: 0, y: 0 },
        extent: Extent {
            width: extent.width,
            height: extent.height,
        },
    };
    repair_frame(cx, state, &r);
}
pub(super) fn name_rect(side: u16) -> Rect {
    Rect {
        corner: Point {
            x: 1,
            y: (side as i16 + 1) * 93,
        },
        extent: Extent {
            width: 216,
            height: 13,
        },
    }
}
pub(super) fn worth(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    side: u16,
    highlight: u16,
) {
    let r = Rect {
        corner: Point {
            x: 217,
            y: (side as i16 + 1) * 93,
        },
        extent: Extent {
            width: 29,
            height: 13,
        },
    };
    if highlight == 4 {
        repair_frame(cx, state, &r);
        return;
    }
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    let font = state
        .menu_font
        .as_ref()
        .unwrap_or_else(|| panic!("menu font not admitted"));
    let value = state.melee_setup.fleet_value[side as usize].to_string();
    context.draw_text(
        font,
        value.as_bytes(),
        Point {
            x: r.corner.x + r.extent.width,
            y: r.corner.y + r.extent.height - 3,
        },
        TextAlign::Right,
        if highlight & 2 == 0 {
            rgb(15, 16, 27)
        } else {
            rgb(23, 24, 29)
        },
    );
}
pub(super) fn name(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    side: u16,
    highlight: u16,
    value: Option<&std::ffi::CStr>,
) -> u32 {
    let r = name_rect(side);
    if highlight == 4 {
        repair_frame(cx, state, &r);
        return 1;
    }
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    let font = state
        .menu_font
        .as_ref()
        .unwrap_or_else(|| panic!("menu font not admitted"));
    let value = value.unwrap_or_else(|| state.melee_setup.teams[side as usize].c_name());
    let baseline = Point {
        x: r.corner.x + 1,
        y: r.corner.y + r.extent.height - 3,
    };
    context.set_font(font);
    context.draw_batch(|| {
        if highlight & 1 == 0 {
            context.draw_text(
                font,
                value.to_bytes(),
                baseline,
                TextAlign::Left,
                if highlight & 2 == 0 {
                    rgb(15, 16, 27)
                } else {
                    rgb(23, 24, 29)
                },
            );
        } else {
            let measured = font.measure(
                value.to_bytes(),
                baseline,
                TextAlign::Left,
                value.to_bytes().len() as u16,
            );
            if measured.rect.extent.width + 2 >= r.extent.width {
                return 0;
            }
            let mut bounds = r;
            context.fill_rectangle(rgb(20, 0, 20), bounds);
            let cursor = state.cur_index as usize;
            for delta in measured.deltas.iter().take(cursor) {
                bounds.corner.x += i16::from(*delta);
            }
            let count = usize::from(measured.characters);
            if cursor < count {
                bounds.corner.x -= 1;
            }
            bounds.extent.width = if highlight & 8 == 0 || cursor == count {
                1
            } else {
                i16::from(measured.deltas[cursor]) + if cursor + 1 == count { 2 } else { 1 }
            };
            bounds.corner.x += 1;
            bounds.corner.y += 1;
            bounds.extent.height -= 2;
            context.fill_rectangle(rgb(31, 31, 31), bounds);
            context.draw_text(
                font,
                value.to_bytes(),
                baseline,
                TextAlign::Left,
                rgb(0, 0, 0),
            );
        }
        1
    })
}
pub(super) fn status(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    message: &std::ffi::CStr,
) {
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    context.with_selected(|| {
        let r = Rect {
            corner: Point { x: 1, y: 201 },
            extent: Extent {
                width: 245,
                height: 38,
            },
        };
        repair_frame(cx, state, &r);
        if message.to_bytes().is_empty() {
            return;
        }
        let font = state
            .menu_font
            .as_ref()
            .unwrap_or_else(|| panic!("menu font not admitted"));
        context.set_font(font);
        let mut baseline = Point { x: 1, y: 0 };
        let leading = font.measure(b"", baseline, TextAlign::Left, 0).leading;
        context.draw_batch(|| {
            context.with_clip(r, || {
                let mut remaining = message;
                while !remaining.to_bytes().is_empty() {
                    baseline.y += leading;
                    let line = crate::comm::text_layout::fit_text_line(
                        remaining,
                        u16::MAX,
                        r.extent.width - 1,
                        u16::MAX,
                        |count| {
                            let bounds = font.measure(
                                remaining.to_bytes(),
                                baseline,
                                TextAlign::Left,
                                count,
                            );
                            (bounds.rect.extent.width, bounds.characters)
                        },
                    );
                    context.draw_text_bounded(
                        font,
                        remaining.to_bytes(),
                        baseline,
                        TextAlign::Left,
                        rgb(0, 20, 0),
                        line.characters,
                    );
                    remaining = std::ffi::CStr::from_bytes_with_nul(
                        &remaining.to_bytes_with_nul()[line.next..],
                    )
                    .unwrap_or_else(|error| panic!("text layout suffix: {error}"));
                }
            })
        });
    });
}
pub(super) fn status_game(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession, index: usize) {
    let message = cx.kernel.game_text(index).to_owned();
    status(cx, state, &message);
}
pub(super) fn connection_box(state: &MeleeSession, kernel: &uqm_engine::Kernel, server: bool) {
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    let size = state
        .menu_target
        .as_ref()
        .unwrap_or_else(|| panic!("menu target not admitted"))
        .rect()
        .extent;
    let font = uqm_engine::graphics::font::FontLease::retain(
        kernel
            .star_con_font
            .unwrap_or_else(|| panic!("connection dialog font not admitted")),
    );
    let rect = Rect {
        corner: Point {
            x: (size.width - 200) >> 1,
            y: (size.height - 30) >> 1,
        },
        extent: Extent {
            width: 200,
            height: 30,
        },
    };
    context.draw_batch(|| {
        context.with_text_state(|| {
            context.draw_shadowed_box(rect, rgb(20, 20, 20), rgb(8, 8, 8), rgb(16, 16, 16));
            let first =
                kernel.game_text(NETMELEE_STRING_BASE as usize + if server { 1 } else { 2 });
            let second = kernel.game_text(NETMELEE_STRING_BASE as usize + 18);
            for (message, y) in [(first, rect.corner.y + 10), (second, rect.corner.y + 26)] {
                context.draw_text(
                    &font,
                    message.to_bytes(),
                    Point {
                        x: size.width >> 1,
                        y,
                    },
                    TextAlign::Center,
                    rgb(0, 0, 0),
                );
            }
        })
    });
}

pub(super) fn status_player(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    player: isize,
) {
    assert!((-1..2).contains(&player));
    if player == -1 {
        status(cx, state, c"");
        return;
    }
    let index = match connection(state, player as usize) {
        None => 0,
        Some(conn) => match conn.state {
            NetState::Unconnected => 0,
            NetState::Connecting => {
                if conn.server {
                    1
                } else {
                    2
                }
            }
            NetState::Init | NetState::InSetup => 3,
            _ => -1,
        },
    };
    if index < 0 {
        status(cx, state, c"");
    } else {
        status_game(cx, state, NETMELEE_STRING_BASE as usize + index as usize);
    }
}
pub(super) fn highlight(
    cx: &mut uqm_engine::battle::Cx<'_>,
    state: &MeleeSession,
    option: u8,
    on: bool,
) {
    let icon = match option {
        4 => Some(if on { 26 } else { 25 }),
        3 => Some(if on { 19 } else { 17 }),
        5 => Some(if on { 24 } else { 22 }),
        2 => Some(if on { 20 } else { 18 }),
        6 => Some(if on { 23 } else { 21 }),
        0 => Some(if on { 36 } else { 35 }),
        8 => Some(if on { 38 } else { 37 }),
        9 => Some(if on { 30 } else { 29 }),
        _ => None,
    };
    if let Some(icon) = icon {
        draw_melee_icon(state, icon);
        return;
    }
    match option {
        1 | 7 => controls(cx, state, usize::from(option == 1), on),
        10 => {
            let s = state;
            if s.phase == crate::supermelee::session::MenuPhase::Editing {
                if s.row < 2 {
                    ship_box(
                        s,
                        s.side,
                        (s.row * 7 + s.col) as usize,
                        s.melee_setup.teams[s.side as usize].ships[(s.row * 7 + s.col) as usize]
                            as u32,
                        on,
                    );
                } else if s.cur_index == u16::MAX {
                    name(cx, state, s.side, if on { 2 } else { 0 }, None);
                    worth(cx, state, s.side, if on { 2 } else { 0 });
                }
            }
        }
        11 => state
            .build_picker
            .as_ref()
            .unwrap_or_else(|| panic!("popup resources not admitted"))
            .draw_icon(&state.catalog, state.current_ship, !on),
        _ => {}
    }
}
/// Call on the graphics thread with loaded melee resources. Pointer arguments
/// must be valid for the call, and player, row, column and ship indices must be in range.
pub fn flash_selection(cx: &mut uqm_engine::battle::Cx<'_>, state: &mut MeleeSession) {
    let now = cx.kernel.input_runtime().input().now().0;
    if let Some(selected) = state.selection_flash(now) {
        let context = state
            .menu_context
            .as_ref()
            .unwrap_or_else(|| panic!("menu context not admitted"));
        context.with_selected(|| highlight(cx, state, state.melee_option, selected));
    }
}
pub(super) fn init_screen(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession) {
    let context = state
        .menu_context
        .as_ref()
        .unwrap_or_else(|| panic!("menu context not admitted"));
    let target = state
        .menu_target
        .as_ref()
        .unwrap_or_else(|| panic!("menu target not admitted"));
    let extent = target.rect().extent;
    context.set_frame(target.clone());
    context.clear_clip();
    context.set_background(uqm_engine::graphics::geometry::Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    });
    context.clear();
    context.set_clip(uqm_engine::graphics::geometry::Rect {
        corner: uqm_engine::graphics::geometry::Point {
            x: SAFE_X,
            y: SAFE_Y,
        },
        extent: uqm_engine::graphics::geometry::Extent {
            width: extent.width - 2 * SAFE_X,
            height: extent.height - 2 * SAFE_Y,
        },
    });
    redraw(cx, state);
}
/// Call on the graphics thread with loaded melee resources. Pointer arguments
/// must be valid for the call, and player, row, column and ship indices must be in range.
pub fn draw_ship_strings(cx: &mut uqm_engine::battle::Cx<'_>, state: &MeleeSession, ship: u32) {
    let context = ContextLease::retain(
        cx.kernel
            .status_context
            .unwrap_or_else(|| panic!("melee status context not admitted")),
    );
    let font = cx.kernel.battle_font();
    context.with_selected(|| {
        let mut rect = context.clip_rect();
        rect.corner.x += (SAFE_X * 2 - 32) + 29;
        rect.corner.y += 76;
        rect.extent.height = SHIP_INFO_HEIGHT as i16;
        context.with_clip(rect, || {
            context.draw_batch(|| {
                if ship == 255 {
                    crate::ui::shipstat::clear_ship_status(&context, 0);
                    let font = font
                        .as_ref()
                        .unwrap_or_else(|| panic!("melee status font not admitted"));
                    context.set_font(font);
                    context.draw_rectangle(
                        rgb(0, 0, 0),
                        Rect {
                            corner: Point { x: 3, y: 4 },
                            extent: Extent {
                                width: 57,
                                height: 60,
                            },
                        },
                    );
                    let base = MELEE_STRING_BASE as usize + if state.row < 2 { 0 } else { 2 };
                    for (index, y) in [(base, 32), (base + 1, 32 + TINY_TEXT_HEIGHT as i16)] {
                        context.draw_text(
                            font,
                            cx.kernel.game_text(index).to_bytes(),
                            Point {
                                x: STATUS_WIDTH as i16 >> 1,
                                y,
                            },
                            TextAlign::Center,
                            rgb(0, 0, 0),
                        );
                    }
                } else {
                    let descriptor = uqm_content::ships::catalog::descriptor_in(
                        cx.kernel,
                        uqm_content::ships::catalog::CatalogIndex::new(ship as u16),
                    )
                    .unwrap_or_else(|| panic!("melee master ship {ship}"));
                    let mut info = *descriptor.info();
                    let graphics =
                        crate::ui::shipstat::StatusGraphics::new(cx.kernel, font.clone());
                    let portrait = uqm_engine::graphics::drawable::ContextFrame::retain(info.icons)
                        .next_frame();
                    let (name, name_count) = descriptor.label(1);
                    let cost = std::ffi::CString::new(info.ship_cost.to_string())
                        .unwrap_or_else(|error| panic!("ship cost caption: {error}"));
                    graphics.draw(
                        &mut info,
                        &portrait,
                        0,
                        None,
                        Some(crate::ui::shipstat::StatusTitle {
                            name,
                            name_count,
                            caption: Some((&cost, u16::MAX)),
                        }),
                    );
                }
            });
        });
    });
}
pub(super) fn current(cx: &mut uqm_engine::battle::Cx<'_>, state: &mut MeleeSession) {
    state.current_ship = if state.row == 2 {
        255
    } else {
        state.melee_setup.teams[state.side as usize].ships[(state.row * 7 + state.col) as usize]
            as u32
    };
    draw_ship_strings(cx, state, state.current_ship);
}
