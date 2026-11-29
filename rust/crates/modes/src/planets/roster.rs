//! Escort selection and crew transfers, ported from `planets/roster.c`.

const SHIP_POS: [(i16, i16); 12] = [
    (3, 62),
    (45, 62),
    (3, 78),
    (45, 78),
    (3, 46),
    (45, 46),
    (3, 94),
    (45, 94),
    (3, 30),
    (45, 30),
    (3, 110),
    (45, 110),
];

fn navigate(
    positions: &[(i16, i16)],
    current: usize,
    horizontal: bool,
    down: bool,
    up: bool,
) -> usize {
    let count = positions.len();
    let top_right = (count + 1) >> 1;
    let mut next = current;
    if count < 2 {
        return next;
    } else if horizontal {
        if next == top_right - 1 {
            next = count - 1;
        } else if next >= top_right {
            next -= top_right;
            if positions[next].1 < positions[current].1 {
                next += 1;
            }
        } else {
            next += top_right;
            if next != top_right && positions[next].1 > positions[current].1 {
                next -= 1;
            }
        }
    } else if down {
        next += 1;
        if next == count {
            next = top_right;
        } else if next == top_right {
            next = 0;
        }
    } else if up {
        if next == 0 {
            next = top_right - 1;
        } else if next == top_right {
            next = count - 1;
        } else {
            next -= 1;
        }
    }
    next
}

fn transfer_crew(crew: &mut u16, maximum: u16, delta: i16) -> bool {
    *crew = crew.wrapping_add_signed(delta);
    if *crew == 0 {
        *crew = 1;
        false
    } else if *crew > maximum && delta > 0 {
        *crew = crew.wrapping_add_signed(-delta);
        false
    } else {
        true
    }
}

fn update_crew(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    world: &mut uqm_engine::World,
    point: (i16, i16),
    delta: i16,
) -> Option<(Option<uqm_engine::graphics::drawable::ContextFrame>, String)> {
    let index = SHIP_POS.iter().position(|candidate| *candidate == point)?;
    let id = world.built_ships_ref().at(index)?;
    let record = world.built_ships_ref();
    let ship = record.get(id);
    let frame = if delta == 0 {
        ship.icons
            .non_null()
            .map(|value| uqm_engine::graphics::drawable::ContextFrame::retain(renderer, value))
    } else {
        None
    };
    let fleets = world.avail_races_ref();
    let maximum = fleets
        .get(
            fleets
                .at(usize::from(ship.race_id))
                .unwrap_or_else(|| panic!("escort fleet")),
        )
        .crew_level;
    let mut ships = world.built_ships();
    let ship = ships.get_mut(id);
    if !transfer_crew(&mut ship.crew_level, maximum, delta) {
        return None;
    }
    let label = if ship.crew_level >= maximum {
        ship.crew_level.to_string()
    } else {
        format!("{}/{}", ship.crew_level, maximum)
    };
    Some((frame, label))
}

pub(crate) mod live {
    use super::{navigate, update_crew, SHIP_POS};
    use crate::ui::sis::capacity::crew_capacity;
    use std::ffi::CString;
    use uqm_engine::input_port::frames::*;
    use uqm_engine::{battle::Cx, observe::Io};

    struct Menu {
        selected: usize,
        positions: Vec<(i16, i16)>,
        point: (i16, i16),
        frame: Option<uqm_engine::graphics::drawable::ContextFrame>,
        context: uqm_engine::graphics::context::ContextLease,
        modifying: bool,
    }

    fn draw(menu: &Menu, filled: bool) {
        let Some(frame) = &menu.frame else {
            return;
        };
        let origin = uqm_engine::graphics::geometry::Point {
            x: menu.point.0,
            y: menu.point.1,
        };
        if filled {
            menu.context
                .draw_filled_stamp(frame, origin, menu.context.foreground());
        } else {
            menu.context.draw_stamp(frame, origin);
        }
    }

    fn flash_crew(kernel: &uqm_engine::Kernel) {
        let status = uqm_engine::graphics::context::ContextLease::require(
            &kernel.renderer,
            kernel.status_context,
        );
        crate::ui::sis::highlight_rect(kernel, &status, crate::ui::sis::status_message_rect());
    }

    fn delta_crew(cx: &mut Cx<'_>, menu: &mut Menu, delta: i16) -> bool {
        let Some((frame, value)) = update_crew(&cx.kernel.renderer, cx.world, menu.point, delta)
        else {
            return false;
        };
        if delta == 0 {
            menu.frame = frame;
        }
        let message =
            CString::new(value).unwrap_or_else(|_| panic!("a crew count has no NUL byte"));
        cx.kernel.sis_highlight.pre_update_flash_rect();
        crate::ui::sis::draw_status_message(cx.kernel, cx.world, Some(&message));
        cx.kernel.sis_highlight.post_update_flash_rect();
        crate::ui::sis::delta_sis_gauges(cx.kernel, cx.world, -delta, 0, 0);
        if delta != 0 {
            flash_crew(cx.kernel);
        }
        true
    }

    fn select(cx: &mut Cx<'_>, menu: &mut Menu, index: usize) {
        menu.point = menu.positions[index];
        menu.frame = None;
        delta_crew(cx, menu, 0);
    }

    fn flash_ship(
        flash: &mut uqm_engine::kernel::roster_flash::RosterFlash,
        menu: &Menu,
        now: u32,
    ) {
        if let Some(color) = flash.advance(|| now) {
            menu.context.set_foreground(color);
            draw(menu, true);
        }
    }

    fn redraw_selection(cx: &mut Cx<'_>, menu: &mut Menu, next: usize) {
        let context = menu.context.clone();
        context.with_batch(|| {
            if next != menu.selected {
                draw(menu, false);
                select(cx, menu, next);
                menu.selected = next;
            }
            let now = cx.kernel.input_runtime().input().now().0;
            flash_ship(&mut cx.kernel.roster_flash, menu, now);
        });
    }

    fn modify(cx: &mut Cx<'_>, input: &uqm_engine::input::InputSession, menu: &mut Menu) -> i32 {
        if cx.world.activity() & (1 << 14) != 0 {
            return 0;
        }
        let pulse = input.pulsed();
        let select_key = pulse.menu[KEY_MENU_SELECT as usize] != 0;
        let cancel = pulse.menu[KEY_MENU_CANCEL as usize] != 0;
        let up = pulse.menu[KEY_MENU_UP as usize] != 0;
        let down = pulse.menu[KEY_MENU_DOWN as usize] != 0;
        let horizontal =
            pulse.menu[KEY_MENU_LEFT as usize] != 0 || pulse.menu[KEY_MENU_RIGHT as usize] != 0;
        if cancel && !menu.modifying {
            return 0;
        } else if select_key || cancel {
            menu.modifying ^= true;
            if !menu.modifying {
                crate::ui::sis::clear_flash(cx.kernel);
                input.controls().set_menu_sounds(15, 16);
            } else {
                menu.context.set_foreground(crate::ui::rgb15(31, 31, 31));
                draw(menu, true);
                flash_crew(cx.kernel);
                input.controls().set_menu_sounds(3, 48);
            }
        } else if menu.modifying {
            let mut delta = 0;
            let mut failed = false;
            if up {
                if cx.world.data.flagship.crew_enlisted != 0 {
                    delta = 1;
                } else {
                    failed = true;
                }
            } else if down {
                let crew = cx.world.data.flagship.crew_enlisted;
                let capacity = crew_capacity(&cx.world.data.flagship);
                if crew < capacity {
                    delta = -1;
                } else {
                    failed = true;
                }
            }
            if delta != 0 {
                // SAFETY: the selected roster entry and its campaign fleet remain live.
                failed = !delta_crew(cx, menu, delta);
            }
            if failed {
                crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 2);
            }
        } else {
            let next = navigate(&menu.positions, menu.selected, horizontal, down, up);
            // SAFETY: the roster retains all ship frames and the selected status context.
            redraw_selection(cx, menu, next);
        }
        cx.kernel.input_runtime().sleep(cx, 840 / 30);
        1
    }

    pub fn roster_menu(cx: &mut Cx<'_>, io: &mut Io<'_>) -> i32 {
        let runtime = cx.kernel.input_runtime();
        let input = runtime.input();
        let count = cx.world.built_ships_ref().count();
        if count == 0 {
            return 0;
        }
        let mut menu = {
            let mut positions = SHIP_POS[..count].to_vec();
            positions.sort_by_key(|point| (point.0, point.1));
            Menu {
                selected: 0,
                positions,
                point: (0, 0),
                frame: None,
                context: uqm_engine::graphics::context::ContextLease::require(
                    &cx.kernel.renderer,
                    cx.kernel.status_context,
                ),
                modifying: false,
            }
        };
        select(cx, &mut menu, 0);
        input.controls().set_menu_sounds(15, 16);
        cx.run_input(io, true, |cx, _| modify(cx, input, &mut menu) != 0);
        draw(&menu, false);
        crate::ui::sis::draw_status_message(cx.kernel, cx.world, None);
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crew_updates_only_the_supplied_world_and_selected_escort() {
        fn world(crew: u16, maximum: u16) -> uqm_engine::World {
            let mut world = uqm_engine::World::new();
            let mut fleets = world.avail_races();
            let id = fleets.alloc().unwrap();
            fleets.get_mut(id).crew_level = maximum;
            fleets.put(id);
            let mut ships = world.built_ships();
            for value in [crew, 3] {
                let id = ships.alloc().unwrap();
                ships.get_mut(id).crew_level = value;
                ships.put(id);
            }
            world
        }
        let renderer = uqm_engine::graphics::renderer::Renderer::new();
        let mut first = world(1, 10);
        let mut second = world(5, 8);
        assert!(update_crew(&renderer, &mut first, SHIP_POS[0], -1).is_none());
        assert_eq!(
            update_crew(&renderer, &mut second, SHIP_POS[0], 1)
                .unwrap()
                .1,
            "6/8"
        );
        assert_eq!(
            update_crew(&renderer, &mut first, SHIP_POS[0], 1)
                .unwrap()
                .1,
            "2/10"
        );
        assert_eq!(
            update_crew(&renderer, &mut first, SHIP_POS[1], 0)
                .unwrap()
                .1,
            "3/10"
        );
        assert!(update_crew(&renderer, &mut first, (0, 0), 1).is_none());
        assert!(update_crew(&renderer, &mut first, SHIP_POS[2], 1).is_none());
    }

    #[test]
    fn crew_transfer_preserves_captain_and_template_capacity() {
        let mut crew = 1;
        assert!(!transfer_crew(&mut crew, 10, -1));
        assert_eq!(crew, 1);
        crew = 10;
        assert!(!transfer_crew(&mut crew, 10, 1));
        assert_eq!(crew, 10);
        assert!(transfer_crew(&mut crew, 10, -1));
        assert_eq!(crew, 9);
        assert!(transfer_crew(&mut crew, 10, 1));
        assert!(transfer_crew(&mut crew, 10, 0));
        crew = 12;
        assert!(transfer_crew(&mut crew, 10, -1));
        assert_eq!(crew, 11);
    }
    #[test]
    fn navigation_wraps_within_each_column_for_every_fleet_size() {
        for count in 1..=12 {
            let mut points = SHIP_POS[..count].to_vec();
            points.sort();
            for current in 0..count {
                let next = navigate(&points, current, false, true, false);
                assert_eq!(navigate(&points, next, false, false, true), current);
                assert!(navigate(&points, current, true, false, false) < count);
            }
        }
    }
    #[test]
    fn horizontal_navigation_uses_the_nearest_row_in_the_other_column() {
        let mut positions = SHIP_POS[..5].to_vec();
        positions.sort();
        assert_eq!(navigate(&positions, 0, true, false, false), 3);
        assert_eq!(navigate(&positions, 2, true, false, false), 4);
        assert_eq!(navigate(&positions, 4, true, false, false), 2);
    }
}
