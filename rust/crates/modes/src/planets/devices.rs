//! Devices menu, ported from `planets/devices.c`.

use super::device_effects::{effect_state, repair_ultron, ULTRON_COMPONENTS};
use crate::comm::locdata::{CColor, CRect};
use crate::planets::generate::identities::{CHMMR_DEFINED, ILWRATH_DEFINED, SAMATRA_DEFINED};
use crate::starbase::gfx::Align;
use crate::starbase::gfx::ContextId;
use crate::starbase::gfx::FontId;
use crate::starbase::gfx::Gfx;
use crate::starbase::gfx::Point;
use crate::starbase::gfx::Rect;
use crate::starbase::gfx::Rgba;
use crate::starbase::gfx::TextDraw;
use crate::starbase::graphics::Graphics;
use uqm_engine::graphics::context::ContextLease;
use uqm_engine::species::ship;
use uqm_engine::state::game_state_keys::{get_game_state as get, set_game_state as set};
use uqm_engine::world::activity::activity_flags::{CHECK_LOAD, START_ENCOUNTER};
use uqm_engine::{battle::Cx, observe::Io};
use uqm_engine::{StoryKey, World};

fn publish(kernel: &uqm_engine::Kernel, io: &mut Io<'_>) {
    io.observer
        .checkpoint(&uqm_engine::observe::CheckpointView::Devices(
            &kernel.device_observation,
        ));
}

use crate::navigation::groups::put_group_info;
use crate::navigation::hyper_transition::save_sis_hyper_state;
use crate::planets::solar_system::SolarSystem;
use uqm_engine::world::fleet::start_sphere_tracking;
use uqm_engine::world::generation::Body;

/// The solar visit a device acts in, with its owner's location save.
#[derive(Clone, Copy)]
pub struct SolarVisit<'a> {
    pub system: &'a SolarSystem,
    pub save_location: fn(&mut uqm_engine::World, &uqm_engine::Kernel, &SolarSystem),
}

impl SolarVisit<'_> {
    fn save(self, cx: &mut Cx<'_>) {
        (self.save_location)(cx.world, cx.kernel, self.system);
    }
}

use crate::ui::util::draw_starcon_box;

struct Menu {
    icons: uqm_engine::graphics::drawable::ContextFrame,
    context: uqm_engine::graphics::context::ContextLease,
    list: Vec<u8>,
    selected: usize,
    top: usize,
}

fn color(r: u8, g: u8, b: u8) -> CColor {
    let c = Rgba::rgb15(r, g, b);
    CColor {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn draw_device(g: &Graphics, id: u8, pos: usize, selected: bool) {
    let y = 33 + pos as i16 * 18 + 2;
    g.set_fg_color(if selected {
        Rgba::rgb15(10, 10, 31)
    } else {
        Rgba::rgb15(0, 0, 20)
    });
    g.fill_rect(Rect {
        corner: Point { x: 20, y },
        width: 41,
        height: 14,
    });
    g.set_font(FontId::Tiny);
    g.set_fg_color(if selected {
        Rgba::rgb15(10, 31, 31)
    } else {
        Rgba::rgb15(0, 20, 20)
    });
    let text = g.game_string(134 + i32::from(id));
    let (first, second) = text.split_once(' ').unwrap_or((&text, ""));
    for (line, offset) in [(first, 0), (second, 7)] {
        g.draw_text(&TextDraw {
            baseline: Point {
                x: 40,
                y: y + 6 + offset,
            },
            align: Align::Center,
            text: line.to_owned(),
        });
    }
}

fn draw(menu: &Menu, g: &Graphics, old: Option<usize>, refresh: bool) {
    g.batch();
    g.set_context(ContextId::Status);
    if refresh {
        let rect = CRect {
            corner: crate::comm::locdata::CPoint { x: 2, y: 20 },
            width: 60,
            height: 109,
        };
        draw_starcon_box(
            &menu.context,
            uqm_engine::graphics::geometry::Rect {
                corner: rect.corner,
                extent: uqm_engine::graphics::geometry::Extent {
                    width: rect.width,
                    height: rect.height,
                },
            },
            1,
            color(16, 16, 16),
            color(8, 8, 8),
            Some(color(0, 0, 20)),
        );
        g.set_font(FontId::StarCon);
        g.set_fg_color(Rgba::rgb15(10, 31, 31));
        g.draw_text(&TextDraw {
            baseline: Point { x: 31, y: 27 },
            align: Align::Center,
            text: g.game_string(133),
        });
        for (pos, id) in menu.list.iter().skip(menu.top).take(5).enumerate() {
            menu.context.draw_stamp(
                &menu.icons.indexed_frame(77 + usize::from(*id)),
                uqm_engine::graphics::geometry::Point {
                    x: 4,
                    y: 34 + pos as i16 * 18,
                },
            );
            draw_device(g, *id, pos, false);
        }
    } else if let Some(old) = old.filter(|old| *old != menu.selected) {
        draw_device(g, menu.list[old], old - menu.top, false);
    }
    draw_device(g, menu.list[menu.selected], menu.selected - menu.top, true);
    g.unbatch();
}

fn reset_groups(world: &mut World) {
    world.encounter_group = 0;
    put_group_info(world, 0, 255);
    world.ip_groups().reinit();
    assert_eq!(world.npc_built_ships_ref().count(), 0);
}

fn orbit_is(solar: Option<&SolarSystem>, planet: u8) -> bool {
    solar.is_some_and(|solar| {
        solar.in_orbit() && solar.selected_body() == Some(Body::Planet(planet))
    })
}

fn use_caster(cx: &mut Cx<'_>, visit: Option<SolarVisit<'_>>, next_activity: &mut u16) -> bool {
    if cx.world.in_hqspace() {
        if get(cx.world, StoryKey::ARILOU_SPACE_SIDE) <= 1 {
            set(cx.world, StoryKey::USED_BROADCASTER, 1);
            return true;
        }
        return false;
    }
    let Some(visit) = visit.filter(|_| cx.world.activity() & 0xff == 4) else {
        return false;
    };
    let solar = visit.system;
    let star = solar.sys.star_index();
    if orbit_is(Some(solar), 1)
        && star == CHMMR_DEFINED
        && get(cx.world, StoryKey::CHMMR_UNLEASHED) == 0
    {
        *next_activity |= CHECK_LOAD;
        cx.world.set_activity(cx.world.activity() | START_ENCOUNTER);
        reset_groups(cx.world);
        set(cx.world, StoryKey::GLOBAL_FLAGS_AND_DATA, 1 << 7);
        visit.save(cx);
        return true;
    }
    let home = star == ILWRATH_DEFINED;
    let mut found = home && start_sphere_tracking(cx.world, u16::from(ship::ILWRATH_SHIP)) != 0;
    if !found {
        let groups = cx.world.ip_groups_ref();
        found = groups
            .head()
            .is_some_and(|id| groups.get(id).race_id == ship::ILWRATH_SHIP);
    }
    if !found {
        return false;
    }
    *next_activity |= CHECK_LOAD;
    cx.world.set_activity(cx.world.activity() | START_ENCOUNTER);
    reset_groups(cx.world);
    set(
        cx.world,
        StoryKey::GLOBAL_FLAGS_AND_DATA,
        if home { 1 << 4 } else { 1 << 5 },
    );
    if solar.in_orbit() {
        visit.save(cx);
    }
    true
}

/// Returns the original DeviceStatus (failure, success, success without sound).
fn invoke(cx: &mut Cx<'_>, visit: Option<SolarVisit<'_>>, id: u8, next_activity: &mut u16) -> u8 {
    match id {
        4..=6 => repair_ultron(cx.world, ULTRON_COMPONENTS[usize::from(id - 4)]),
        3 => {
            let Some(solar) = visit
                .map(|visit| visit.system)
                .filter(|solar| cx.world.activity() & 0xff == 4 && solar.in_orbit())
            else {
                return 0;
            };
            crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 3);
            let context = ContextLease::require(&cx.kernel.renderer, cx.kernel.status_context);
            let deadline = context.fade_screen(250, 840).wrapping_add(1680);
            cx.kernel.input_runtime().sleep_until(cx, deadline);
            let star = solar.sys.star_index();
            if star != CHMMR_DEFINED || !orbit_is(Some(solar), 1) {
                context.fade_screen(253, 1680);
            } else {
                set(cx.world, StoryKey::CHMMR_EMERGING, 1);
                cx.world.set_activity(cx.world.activity() | START_ENCOUNTER);
                reset_groups(cx.world);
                crate::comm::dispatch::clone_npc_fragment(cx.world, ship::CHMMR_SHIP, 0);
            }
            2
        }
        2 => {
            set(cx.world, StoryKey::UTWIG_BOMB, 0);
            cx.world.set_activity(cx.world.activity() & !0x0200);
            cx.world.data.flagship.crew_enlisted = u16::MAX;
            1
        }
        1 => {
            *next_activity |= CHECK_LOAD;
            cx.world.set_activity(cx.world.activity() | START_ENCOUNTER);
            set(cx.world, StoryKey::GLOBAL_FLAGS_AND_DATA, 0);
            if cx.world.in_hqspace() {
                if cx.world.encounters_ref().head().is_some() {
                    set(cx.world, StoryKey::SHIP_TO_COMPEL, 1);
                }
                cx.world.set_activity(cx.world.activity() & !0x0200);
                save_sis_hyper_state(cx);
            } else {
                cx.world.encounter_group = 0;
                if cx.world.ip_groups_ref().head().is_some() {
                    set(cx.world, StoryKey::SHIP_TO_COMPEL, 1);
                    reset_groups(cx.world);
                }
                let Some(visit) = visit else {
                    panic!("device effect requires a solar visit");
                };
                let solar = visit.system;
                let star = solar.sys.star_index();
                if star == SAMATRA_DEFINED {
                    set(cx.world, StoryKey::READY_TO_CONFUSE_URQUAN, 1);
                }
                if solar.in_orbit() {
                    visit.save(cx);
                }
            }
            1
        }
        12 | 13 => u8::from(use_caster(cx, visit, next_activity)),
        0 => {
            if !cx.world.in_hyper_space() || cx.world.data.flagship.fuel_on_board < 1000 {
                return 0;
            }
            cx.world.data.flagship.fuel_on_board -= 1000;
            set(cx.world, StoryKey::PORTAL_COUNTER, 1);
            1
        }
        _ => 0,
    }
}

fn frame(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    input: &uqm_engine::input::InputSession,
    visit: Option<SolarVisit<'_>>,
    menu: &mut Menu,
    next_activity: &mut u16,
) -> i32 {
    let keys = input.pulsed().menu;
    if cx.world.activity() & 0x4000 != 0 || keys[10] != 0 {
        return 0;
    }
    if keys[9] != 0 {
        let id = menu.list[menu.selected];
        let before = effect_state(cx.world);
        let status = invoke(cx, visit, id, next_activity);
        if status == 0 {
            crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 2);
        } else if status == 1 {
            crate::ui::settings::play_menu_sound(cx.kernel, cx.world, 3);
        }
        if status != 0 {
            let after = effect_state(cx.world);
            let verified = super::device_effects::device_effect_holds(id, &before, &after);
            let state = before
                .iter()
                .map(|(key, value)| format!("before_{key}={value},after_{key}={}", after[key]))
                .collect::<Vec<_>>()
                .join(",");
            let obs = &mut cx.kernel.device_observation;
            let generation = obs.activation.as_ref().map_or(1, |(n, _, _, _)| n + 1);
            obs.activation = Some((generation, id, state, verified));
            publish(cx.kernel, io);
        }
        return i32::from(status == 0);
    }
    let delta = if keys[5] != 0 || keys[7] != 0 {
        -1
    } else if keys[6] != 0 || keys[8] != 0 {
        1
    } else if keys[13] != 0 {
        5
    } else if keys[12] != 0 {
        -5
    } else {
        0
    };
    let next = (menu.selected as i32 + delta).clamp(0, menu.list.len() as i32 - 1) as usize;
    if next != menu.selected {
        let old = menu.selected;
        menu.selected = next;
        let top = if next < menu.top || next >= menu.top + 5 {
            next - next % 5
        } else {
            menu.top
        };
        let refresh = top != menu.top;
        menu.top = top;
        draw(
            menu,
            &Graphics::new(cx.kernel, cx.screen_dimensions(), &menu.context),
            Some(old),
            refresh,
        );
        cx.kernel.device_observation.selected = next;
        publish(cx.kernel, io);
    }
    cx.kernel.input_runtime().sleep(cx, 840 / 30);
    1
}

pub fn devices_menu(cx: &mut Cx<'_>, io: &mut Io<'_>, visit: Option<SolarVisit<'_>>) -> i32 {
    let runtime = cx.kernel.input_runtime();
    let input = runtime.input();
    let Some(mut menu) = prepare_devices_menu(cx) else {
        return 0;
    };
    input
        .controls()
        .set_menu_sounds(0x000f | 0x0080 | 0x0100, 0x0010);
    publish(cx.kernel, io);
    cx.run_input(io, true, |cx, io| {
        let mut next_activity = 0;
        let result = frame(cx, io, input, visit, &mut menu, &mut next_activity) != 0;
        cx.world.next_activity |= next_activity;
        result
    });
    input.controls().set_menu_sounds(0x000f, 0x0010);
    cx.kernel.device_observation.list = None;
    publish(cx.kernel, io);
    if cx.world.data.flagship.crew_enlisted == u16::MAX || cx.world.activity() & 0x4000 != 0 {
        return 0;
    }
    {
        let dimensions = cx.screen_dimensions();
        crate::ui::sis::clear_sis_rect(cx.kernel, cx.world, dimensions, 8)
    };
    i32::from(
        cx.world.story_state(StoryKey::PORTAL_COUNTER) == 0
            && cx.world.activity() & START_ENCOUNTER == 0
            && cx.world.data.flagship.crew_enlisted != u16::MAX,
    )
}

fn prepare_devices_menu(cx: &mut Cx<'_>) -> Option<Menu> {
    let list = super::device_effects::inventory(cx.world, 28);
    if list.is_empty() {
        return None;
    }
    let menu = Menu {
        icons: uqm_engine::graphics::drawable::ContextFrame::retain(
            &cx.kernel.renderer,
            cx.kernel.misc_data_frame,
        ),
        context: uqm_engine::graphics::context::ContextLease::require(
            &cx.kernel.renderer,
            cx.kernel.status_context,
        ),
        list,
        selected: 0,
        top: 0,
    };
    cx.kernel.device_observation.list = Some(menu.list.clone());
    cx.kernel.device_observation.selected = 0;
    draw(
        &menu,
        &Graphics::new(cx.kernel, cx.screen_dimensions(), &menu.context),
        None,
        true,
    );
    Some(menu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{state::game_state::StoryState, world::activity::ActivityKind, Game};

    #[test]
    fn portal_spawner_spends_exact_fuel_and_rejects_an_empty_tank() {
        let mut game = Game::new();
        game.world.story = Some(StoryState::new());
        game.world.set_activity(ActivityKind::InHyperspace as u16);
        game.world.data.flagship.fuel_on_board = 1000;
        game.with_context(|cx| {
            let mut next = 0;
            assert_eq!(invoke(cx, None, 0, &mut next), 1);
            assert_eq!(cx.world.data.flagship.fuel_on_board, 0);
            assert_eq!(cx.world.story_state(StoryKey::PORTAL_COUNTER), 1);
            assert_eq!(invoke(cx, None, 0, &mut next), 0);
            assert_eq!(cx.world.data.flagship.fuel_on_board, 0);
            assert_eq!(next, 0);
        });
    }
}
