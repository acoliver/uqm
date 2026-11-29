//! Flagship gauges borrow campaign state and retained display resources.
use super::*;
use crate::starbase::ids;
use crate::starbase::module_guard;
use crate::starbase::platform::StatusMessageMode;
use crate::starbase::sis_modules as equipment;
use crate::starbase::sis_modules::ModuleType;
use std::ffi::{CStr, CString};
use uqm_engine::graphics::{
    drawable::ContextFrame, drawable::FrameId, font::FontLease, geometry::Extent, geometry::Point,
    geometry::Rect, geometry::TextAlign,
};
use uqm_engine::World;

pub const UNDEFINED_DELTA: i16 = 0x7fff;

fn frame(renderer: &uqm_engine::graphics::renderer::Renderer, raw: FrameId) -> ContextFrame {
    ContextFrame::retain(renderer, raw)
}
fn font(kernel: &Kernel) -> FontLease {
    kernel
        .tiny_font_lease()
        .unwrap_or_else(|| panic!("SIS gauges require the tiny font"))
}
fn name(bytes: &[u8]) -> &CStr {
    CStr::from_bytes_until_nul(bytes)
        .unwrap_or_else(|error| panic!("unterminated flagship name: {error}"))
}
fn number(value: impl ToString) -> CString {
    CString::new(value.to_string()).unwrap_or_else(|error| panic!("invalid gauge label: {error}"))
}
pub fn gauge_rect(crew: bool) -> Rect {
    Rect {
        corner: Point {
            x: 20,
            y: if crew { 117 } else { 38 },
        },
        extent: Extent {
            width: 24,
            height: 5,
        },
    }
}
fn update_crew(state: &mut uqm_engine::world::SisState, delta: i16) {
    if delta == 0 || delta == UNDEFINED_DELTA {
        return;
    }
    let capacity = capacity::crew_capacity(state);
    state.crew_enlisted = if delta < 0 && state.crew_enlisted <= (-i32::from(delta)) as u16 {
        0
    } else {
        ((i32::from(state.crew_enlisted) + i32::from(delta)) as u16).min(capacity)
    };
}
fn update_resources(state: &mut uqm_engine::world::SisState, delta: i16, mode: u32) {
    if delta == 0 || delta == UNDEFINED_DELTA {
        return;
    }
    state.res_units = if delta < 0 && state.res_units <= (-i32::from(delta)) as u32 {
        0
    } else {
        state.res_units.wrapping_add(i32::from(delta) as u32)
    };
    assert_eq!(mode, StatusMessageMode::ResUnits as u32);
}
fn draw_number(context: &ContextLease, font: &FontLease, crew: bool, value: u16) {
    let rect = gauge_rect(crew);
    context.fill_rectangle(rgb15(0, 0, 0), rect);
    context.draw_text(
        font,
        number(value).to_bytes(),
        Point {
            x: 32,
            y: rect.corner.y + rect.extent.height,
        },
        TextAlign::Center,
        if crew {
            rgb15(0, 14, 0)
        } else {
            rgb15(19, 0, 0)
        },
    );
}
pub fn draw_captains_name(kernel: &Kernel, world: &World) {
    let context = ContextLease::require(&kernel.renderer, kernel.status_context);
    context.with_text_state(|| {
        context.fill_rectangle(
            rgb15(0, 0, 20),
            Rect {
                corner: Point { x: 3, y: 10 },
                extent: Extent {
                    width: 58,
                    height: 7,
                },
            },
        );
        context.draw_text(
            &font(kernel),
            name(&world.data.flagship.commander_name).to_bytes(),
            Point { x: 31, y: 16 },
            TextAlign::Center,
            rgb15(22, 11, 31),
        );
    });
}
pub fn draw_flagship_name(kernel: &Kernel, world: &World, width: i32, status: bool) {
    let context = ContextLease::require(
        &kernel.renderer,
        if status {
            kernel.status_context
        } else {
            kernel.space_context
        },
    );
    let font = if status {
        kernel
            .star_con_font
            .map(|value| FontLease::retain(&kernel.renderer, value))
    } else {
        kernel.micro_font_lease()
    }
    .unwrap_or_else(|| panic!("flagship name requires its font"));
    let rect = Rect {
        corner: Point {
            x: if status { 2 } else { 0 },
            y: if status { 20 } else { 1 },
        },
        extent: Extent {
            width: if status { 60 } else { (width - 78) as i16 },
            height: 7,
        },
    };
    let text = if status {
        name(&world.data.flagship.ship_name).to_owned()
    } else {
        let mut bytes = kernel
            .game_text((ids::NAMING_STRING_BASE + 1) as usize)
            .to_bytes()
            .to_vec();
        bytes.push(b' ');
        bytes.extend_from_slice(name(&world.data.flagship.ship_name).to_bytes());
        bytes.truncate(249);
        bytes.make_ascii_uppercase();
        CString::new(bytes).unwrap_or_else(|error| panic!("invalid flagship title: {error}"))
    };
    let gradient = (kernel.configuration.preferences().fonts == OPT_PC).then(|| {
        frame(&kernel.renderer, kernel.font_grad_frame).indexed_frame(if status { 0 } else { 3 })
    });
    context.with_text_state(|| {
        context.with_font_effect(None, || {
            context.fill_rectangle(rgb15(0, 0, 0), rect);
            context.with_font_effect(gradient.as_ref(), || {
                context.draw_text(
                    &font,
                    text.to_bytes(),
                    Point {
                        x: rect.corner.x + (rect.extent.width >> 1),
                        y: rect.corner.y + 7 - i16::from(status),
                    },
                    TextAlign::Center,
                    if gradient.is_some() {
                        rgb15(0, 0, 0)
                    } else {
                        rgb15(20, 10, 0)
                    },
                )
            });
        })
    });
}
pub fn draw_landers(kernel: &Kernel, world: &World) {
    let context = ContextLease::require(&kernel.renderer, kernel.status_context);
    {
        let lander = frame(&kernel.renderer, kernel.flag_stat_frame).next_frame();
        let mut rect = lander.rect();
        let count = i32::from(world.data.flagship.num_landers);
        rect.corner.x = (32 - i32::from(rect.corner.x)) as i16;
        let mut origin = Point {
            x: (i32::from(rect.corner.x)
                - ((i32::from(rect.extent.width) * count + 2 * (count - 1)) >> 1))
                as i16,
            y: 29,
        };
        let spacing = rect.extent.width + 2;
        rect.extent.width = (i32::from(rect.extent.width) * ids::MAX_LANDERS as i32
            + 2 * (ids::MAX_LANDERS as i32 - 1)
            + 2) as i16;
        rect.corner.x -= rect.extent.width >> 1;
        rect.corner.y += origin.y;
        context.fill_rectangle(rgb15(0, 0, 0), rect);
        for _ in 0..count {
            context.draw_stamp(&lander, origin);
            origin.x = origin.x.wrapping_add(spacing);
        }
    };
}
pub fn draw_storage_bays(kernel: &Kernel, world: &World, refresh: bool) {
    let context = ContextLease::require(&kernel.renderer, kernel.status_context);
    {
        let state = &world.data.flagship;
        let mut rect = Rect {
            corner: Point { x: 0, y: 123 },
            extent: Extent {
                width: 2,
                height: 4,
            },
        };
        if refresh {
            rect.extent.width = (equipment::NUM_MODULE_SLOTS * 3) as i16;
            rect.corner.x = 32 - (rect.extent.width >> 1);
            context.fill_rectangle(rgb15(0, 0, 0), rect);
            rect.extent.width = 2;
        }
        let mut bays = state
            .module_slots
            .iter()
            .filter(|&&m| m == ModuleType::StorageBay as u8)
            .count() as u8;
        if bays == 0 {
            return;
        }
        rect.corner.x = (32 - ((i32::from(bays) * 3) >> 1)) as i16;
        let mut mass = state.total_element_mass;
        while mass >= module_guard::STORAGE_BAY_CAPACITY as u16 {
            context.fill_rectangle(rgb15(10, 10, 10), rect);
            rect.corner.x += 3;
            bays = bays.wrapping_sub(1);
            mass -= module_guard::STORAGE_BAY_CAPACITY as u16;
        }
        rect.extent.height = ((4 * i32::from(mass) + module_guard::STORAGE_BAY_CAPACITY as i32 - 1)
            / module_guard::STORAGE_BAY_CAPACITY as i32) as i16;
        if rect.extent.height != 0 {
            rect.corner.y += 4 - rect.extent.height;
            context.fill_rectangle(rgb15(10, 10, 10), rect);
            rect.extent.height = 4 - rect.extent.height;
            if rect.extent.height != 0 {
                rect.corner.y = 123;
                context.fill_rectangle(rgb15(6, 6, 6), rect);
            }
            rect.corner.x += 3;
            bays = bays.wrapping_sub(1);
        }
        rect.extent.height = 4;
        for _ in 0..bays {
            context.fill_rectangle(rgb15(6, 6, 6), rect);
            rect.corner.x += 3;
        }
    };
}
fn draw_slots(
    context: &ContextLease,
    frames: &ContextFrame,
    slots: &[u8],
    mut y: i16,
    mode: usize,
) {
    for &piece in slots {
        if piece < equipment::NUM_MODULES as u8 {
            let image = frames.indexed_frame(usize::from(piece) + 1 + mode);
            context.draw_stamp(&image, Point { x: 1, y });
            if mode != 2 {
                context.draw_stamp(&image.next_frame(), Point { x: 1, y });
            }
        }
        y = y.wrapping_sub(3);
    }
}
fn draw_pc_sis(kernel: &Kernel, context: &ContextLease) {
    let font = font(kernel);
    let gradients = frame(&kernel.renderer, kernel.font_grad_frame);
    let mut rect = gauge_rect(false);
    let mut baseline = Point {
        x: 32,
        y: rect.corner.y - 1,
    };
    rect.corner.y -= 6;
    rect.corner.x -= 1;
    rect.extent.width += 2;
    for (index, effect) in [(3, 1), (4, 2)] {
        context.fill_rectangle(rgb15(0, 0, 0), rect);
        context.with_font_effect(Some(&gradients.indexed_frame(effect)), || {
            context.draw_text(
                &font,
                kernel
                    .game_text((ids::STATUS_STRING_BASE + index) as usize)
                    .to_bytes(),
                baseline,
                TextAlign::Center,
                rgb15(0, 0, 0),
            )
        });
        rect.corner.y += 79;
        baseline.y += 79;
    }
    rect = Rect {
        corner: Point { x: 3, y: 3 },
        extent: Extent {
            width: 58,
            height: 7,
        },
    };
    context.fill_rectangle(rgb15(0, 0, 20), rect);
    context.with_font_effect(None, || {
        context.draw_text(
            &font,
            kernel
                .game_text((ids::STATUS_STRING_BASE + 5) as usize)
                .to_bytes(),
            Point { x: 32, y: 9 },
            TextAlign::Center,
            rgb15(2, 4, 30),
        )
    });
}
fn draw_full_panel(kernel: &Kernel, world: &World, context: &ContextLease) {
    let frames = frame(&kernel.renderer, kernel.flag_stat_frame);
    context.draw_stamp(&frames, Point { x: 0, y: 0 });
    if kernel.configuration.preferences().fonts == OPT_PC {
        draw_pc_sis(kernel, context);
    }
    let state = &world.data.flagship;
    draw_slots(context, &frames, &state.drive_slots, 0, 0);
    draw_slots(context, &frames, &state.jet_slots, 0, 1);
    draw_slots(context, &frames, &state.module_slots, 1, 2);
    let points = [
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
    let ships = world.built_ships_ref();
    for (id, (x, y)) in std::iter::successors(ships.head(), |&id| ships.succ(id)).zip(points) {
        let resources = world.fleet_resources(ships.get(id).species_id);
        context.draw_stamp(
            &frame(&kernel.renderer, resources.icon().raw()),
            Point { x, y },
        );
    }
}
pub fn draw_fuel_change(
    kernel: &Kernel,
    world: &World,
    change: uqm_engine::world::fuel::FuelChange,
) {
    let context = ContextLease::require(&kernel.renderer, kernel.status_context);
    context.with_batch(|| {
        let font = font(kernel);
        context.set_font(&font);
        if change.displayed_units_changed() {
            draw_number(
                &context,
                &font,
                false,
                (world.data.flagship.fuel_on_board / equipment::FUEL_TANK_SCALE) as u16,
            );
        }
    });
}

pub fn delta_sis_gauges(kernel: &Kernel, world: &mut World, crew: i16, fuel: i16, resources: i32) {
    if crew == 0 && fuel == 0 && resources == 0 {
        return;
    }
    let fuel_changed = if fuel == UNDEFINED_DELTA {
        true
    } else {
        let capacity = capacity::fuel_capacity(&world.data.flagship);
        world
            .data
            .flagship
            .change_fuel(fuel, capacity)
            .displayed_units_changed()
    };
    let context = ContextLease::require(&kernel.renderer, kernel.status_context);
    context.with_batch(|| {
        if crew == UNDEFINED_DELTA {
            draw_full_panel(kernel, world, &context);
        }
        let font = font(kernel);
        context.set_font(&font);
        update_crew(&mut world.data.flagship, crew);
        if crew != 0 {
            draw_number(&context, &font, true, world.data.flagship.crew_enlisted);
        }
        if fuel_changed {
            draw_number(
                &context,
                &font,
                false,
                (world.data.flagship.fuel_on_board / equipment::FUEL_TANK_SCALE) as u16,
            );
        }
        if crew == UNDEFINED_DELTA {
            draw_flagship_name(kernel, world, 0, true);
            draw_captains_name(kernel, world);
            draw_landers(kernel, world);
            draw_storage_bays(kernel, world, false);
        }
        let resources = resources as i16;
        if resources != 0 {
            update_resources(
                &mut world.data.flagship,
                resources,
                kernel.status_message_mode,
            );
            if resources == UNDEFINED_DELTA {
                context.fill_rectangle(rgb15(0, 8, 0), status::message_rect());
            }
            draw_status_message(kernel, world, None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn owned_gauges_and_border_draw_without_publishing_campaign_state() {
        if !uqm_engine::test_support::native_process::own_graphics_process("ui::sis::gauges::tests::owned_gauges_and_border_draw_without_publishing_campaign_state") { return; }
        use uqm_engine::graphics::drawable::LoadedDrawable;
        use uqm_engine::test_support::campaign_display::CampaignDisplay;
        let mut game = crate::test_support::native_game();
        let display = CampaignDisplay::install(&mut game)
            .unwrap_or_else(|error| panic!("gauge fixture: {error}"));
        game.kernel
            .install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
                vec![b"A\0".to_vec(); (ids::STATUS_STRING_BASE + 6) as usize],
            ));
        let font = font(&game.kernel);
        game.kernel.screen_context = game.kernel.status_context;
        let space_owner = uqm_engine::graphics::context::LoadedContext::create(
            &game.kernel.renderer,
            c"gauge-space",
        );
        let space = space_owner.context();
        game.kernel.space_context = Some(space);
        let frames = LoadedDrawable::create(&game.kernel.renderer, 8, 64, 140, 100)
            .unwrap_or_else(|| panic!("gauge frames"));
        game.kernel.flag_stat_frame = frames
            .lease()
            .frame(0)
            .unwrap_or_else(|| panic!("gauge frame"));
        game.kernel.font_grad_frame = game.kernel.flag_stat_frame;
        let context = ContextLease::require(&game.kernel.renderer, game.kernel.status_context);
        context.set_frame(ContextFrame::retain(
            &game.kernel.renderer,
            game.kernel.screen,
        ));
        game.world
            .data
            .flagship
            .module_slots
            .fill(equipment::NUM_MODULES as u8);
        game.world
            .data
            .flagship
            .drive_slots
            .fill(equipment::NUM_MODULES as u8);
        game.world
            .data
            .flagship
            .jet_slots
            .fill(equipment::NUM_MODULES as u8);
        game.world.data.flagship.module_slots[0] = ModuleType::CrewPod as u8;
        game.world.data.flagship.module_slots[1] = ModuleType::StorageBay as u8;
        game.world.data.flagship.num_landers = 2;
        game.world.data.flagship.total_element_mass = 625;
        game.world.data.flagship.commander_name[..2].copy_from_slice(b"A\0");
        game.world.data.flagship.ship_name[..2].copy_from_slice(b"A\0");
        game.kernel
            .set_status_message_mode(StatusMessageMode::ResUnits as u32);
        delta_sis_gauges(&game.kernel, &mut game.world, 0, 0, 0);
        delta_sis_gauges(&game.kernel, &mut game.world, 5, 10, 20);
        assert_eq!(
            (
                game.world.data.flagship.crew_enlisted,
                game.world.data.flagship.res_units
            ),
            (5, 20)
        );
        for fonts in [OPT_PC, 1] {
            game.kernel
                .configuration
                .update_preferences(|preferences| preferences.fonts = fonts);
            delta_sis_gauges(
                &game.kernel,
                &mut game.world,
                UNDEFINED_DELTA,
                UNDEFINED_DELTA,
                i32::from(UNDEFINED_DELTA),
            );
            draw_flagship_name(&game.kernel, &game.world, 320, false);
        }
        draw_storage_bays(&game.kernel, &game.world, true);
        game.world.data.flagship.total_element_mass = 0;
        game.world
            .data
            .flagship
            .module_slots
            .fill(equipment::NUM_MODULES as u8);
        draw_storage_bays(&game.kernel, &game.world, true);
        crate::ui::border::draw_sis_frame(&game.kernel, &mut game.world, (320, 240));
        assert_eq!(
            (
                ContextLease::require(&game.kernel.renderer, Some(space))
                    .clip_rect()
                    .corner
                    .x,
                ContextLease::require(&game.kernel.renderer, Some(space))
                    .clip_rect()
                    .extent
                    .width
            ),
            (7, 242)
        );
        context.flush();
        game.kernel.flag_stat_frame = uqm_engine::graphics::drawable::FrameId::NULL;
        game.kernel.font_grad_frame = uqm_engine::graphics::drawable::FrameId::NULL;
        drop(context);
        drop(font);
        drop(frames);
        drop(space_owner);
        display.finish(game);
    }

    #[test]
    fn gauge_updates_preserve_saturation_wrapping_and_refresh_sentinels() {
        let mut state = uqm_engine::World::new().data.flagship;
        state.crew_enlisted = 40;
        state.fuel_on_board = 105;
        state.res_units = 10;
        state.module_slots[0] = ModuleType::CrewPod as u8;
        update_crew(&mut state, 20);
        assert_eq!(state.crew_enlisted, 50);
        update_crew(&mut state, -60);
        assert_eq!(state.crew_enlisted, 0);
        update_crew(&mut state, UNDEFINED_DELTA);
        assert_eq!(state.crew_enlisted, 0);
        let capacity = capacity::fuel_capacity(&state);
        assert!(!state.change_fuel(-1, capacity).displayed_units_changed());
        assert_eq!(state.fuel_on_board, 104);
        assert!(state.change_fuel(-200, capacity).displayed_units_changed());
        assert_eq!(state.fuel_on_board, 0);
        let before = state.fuel_on_board;
        assert_eq!(state.change_fuel(0, capacity).after, before);
        update_resources(&mut state, -11, StatusMessageMode::ResUnits as u32);
        assert_eq!(state.res_units, 0);
        state.res_units = u32::MAX;
        update_resources(&mut state, 2, StatusMessageMode::ResUnits as u32);
        assert_eq!(state.res_units, 1);
    }
}
