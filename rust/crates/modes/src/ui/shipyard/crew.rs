//! Campaign crew-purchase accounting.

use crate::starbase::shipyard::SHIP_COST;
use crate::ui::{
    rgb15,
    shipyard_layout::{escort_ship_rect, SHIP_WIN_WIDTH},
    sis::delta_sis_gauges,
};
use uqm_engine::graphics::{
    context::ContextLease, geometry::Color, geometry::Point, geometry::Rect, geometry::TextAlign,
};
use uqm_engine::input::InputSession;
use uqm_engine::{
    battle::{link_queue::LinkId, Cx},
    world::queues::Fragment,
    StoryKey, World,
};

const BLACK: Color = rgb15(0, 0, 0);

pub(super) fn purchased_crew(world: &World) -> i16 {
    u16::from_le_bytes([
        world.story_state(StoryKey::CREW_PURCHASED0) as u8,
        world.story_state(StoryKey::CREW_PURCHASED1) as u8,
    ]) as i16
}

pub(super) fn crew_transaction(cx: &mut Cx<'_>, delta: i16, redraw: impl FnOnce(&mut Cx<'_>)) {
    if delta == 0 {
        return;
    }
    let mut bought = purchased_crew(cx.world).wrapping_add(delta);
    if bought < 0 {
        bought = if delta < 0 { 0 } else { 0x7fff };
    } else if delta > 0 {
        if bought as i32 >= crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD
            && (bought as i32 - delta as i32) < crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD
        {
            cx.world.data.game.crew_cost += 2;
            redraw(cx);
        }
    } else if (bought as i32) < crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD
        && bought as i32 - delta as i32 >= crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD
    {
        cx.world.data.game.crew_cost -= 2;
        redraw(cx);
    }
    if uqm_engine::world::fleet::check_alliance(
        cx.world,
        uqm_engine::species::ship::SHOFIXTI_SHIP as u16,
    ) != (crate::starbase::platform::AlliedState::GoodGuy as u16)
    {
        cx.world
            .set_story_state(StoryKey::CREW_PURCHASED0, bought as u8 as u32);
        cx.world
            .set_story_state(StoryKey::CREW_PURCHASED1, ((bought as u16) >> 8) as u32);
    }
}

pub(super) fn label(world: &mut World, id: LinkId<Fragment>) -> (bool, String) {
    let ship = *world.built_ships().get(id);
    let max_crew = {
        let races = world.avail_races();
        let Some(template) = races.at(usize::from(ship.race_id)) else {
            panic!("a hangar ship must have a fleet template");
        };
        races.get(template).crew_level
    };
    let buffer = if ship.crew_level >= max_crew {
        format!("{}\0", ship.crew_level)
    } else if ship.crew_level == 0 {
        String::from("SCRAP\0")
    } else {
        format!("{}/{}\0", ship.crew_level, max_crew)
    };
    (ship.crew_level != 0, buffer)
}

/// Draw an escort's crew label through `context`, with its font.
pub(super) fn show_ship_crew(
    context: &ContextLease,
    world: &mut World,
    id: LinkId<Fragment>,
    rect: &Rect,
) {
    let (has_crew, buffer) = label(world, id);
    let mut r = *rect;
    let baseline = Point {
        x: r.corner.x + (r.extent.width >> 1),
        y: r.corner.y + r.extent.height - 1,
    };
    if r.corner.y != 0 {
        r.corner.y = baseline.y - 6;
        r.extent.width = SHIP_WIN_WIDTH;
        r.extent.height = 6;
        context.fill_rectangle(BLACK, r);
    }
    context.set_foreground(if has_crew {
        rgb15(0, 0x14, 0)
    } else {
        rgb15(0x12, 0, 0)
    });
    super::session::text(context, &buffer, baseline, TextAlign::Center);
}

pub(super) fn dms_hire_escort_ship_crew(cx: &mut Cx<'_>, id: LinkId<Fragment>) -> i16 {
    let res_units = cx.world.data.flagship.res_units;
    let crew_cost = cx.world.data.game.crew_cost;
    let ship = *cx.world.built_ships().get(id);
    let max_crew = {
        let races = cx.world.avail_races();
        let Some(template) = races.at(usize::from(ship.race_id)) else {
            panic!("a hangar ship must have a fleet template");
        };
        races.get(template).crew_level
    };
    if res_units < crew_cost as u32 {
        return 0;
    }
    if ship.crew_level >= ship.max_crew || ship.crew_level >= max_crew {
        return 0;
    }
    let cost = if ship.crew_level > 0 {
        -(crew_cost as i32)
    } else {
        -(SHIP_COST[ship.race_id as usize] as i32)
    };
    delta_sis_gauges(cx.kernel, cx.world, 0, 0, cost);
    cx.world.built_ships().get_mut(id).crew_level += 1;
    cx.kernel.sis_highlight.pre_update_flash_rect();
    let slot = cx.world.built_ships().get(id).index;
    let r = escort_ship_rect(slot);
    let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
    show_ship_crew(&space, cx.world, id, &r);
    cx.kernel.sis_highlight.post_update_flash_rect();
    1
}

pub(super) fn dms_dismiss_escort_ship_crew(cx: &mut Cx<'_>, id: LinkId<Fragment>) -> i16 {
    let ship = *cx.world.built_ships().get(id);
    let mut delta = 0;
    if ship.crew_level > 0 {
        let cost = if ship.crew_level > 1 {
            let bought = purchased_crew(cx.world);
            cx.world.data.game.crew_cost as i32
                - if bought == crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD as i16 {
                    2
                } else {
                    0
                }
        } else {
            SHIP_COST[ship.race_id as usize] as i32
        };
        delta_sis_gauges(cx.kernel, cx.world, 0, 0, cost);
        delta = -1;
        cx.world.built_ships().get_mut(id).crew_level -= 1;
    } else {
        crate::ui::settings::play_menu_failure(cx.kernel, cx.world);
    }
    cx.kernel.sis_highlight.pre_update_flash_rect();
    let slot = cx.world.built_ships().get(id).index;
    let r = escort_ship_rect(slot);
    let space = ContextLease::require(&cx.kernel.renderer, cx.kernel.space_context);
    show_ship_crew(&space, cx.world, id, &r);
    cx.kernel.sis_highlight.post_update_flash_rect();
    delta
}

pub(super) fn dms_hire_flag_ship_crew(cx: &mut Cx<'_>, input: &InputSession) -> i16 {
    let Some(cell) = super::sis::capacity::crew_cell(
        &cx.world.data.flagship,
        input.preferences().fonts == crate::ui::settings::OPT_PC,
    ) else {
        return 0;
    };
    let context = uqm_engine::graphics::context::ContextLease::require(
        &cx.kernel.renderer,
        cx.kernel.space_context,
    );
    if cx.world.data.flagship.res_units < cx.world.data.game.crew_cost as u32 {
        context.set_foreground(cell.foreground);
        return 0;
    }
    context.draw_point(cell.foreground, cell.point);
    cx.kernel.sis_highlight.pre_update_flash_rect();
    let cost = -(cx.world.data.game.crew_cost as i32);
    delta_sis_gauges(cx.kernel, cx.world, 1, 0, cost);
    cx.kernel.sis_highlight.post_update_flash_rect();
    1
}

pub(super) fn dms_dismiss_flag_ship_crew(cx: &mut Cx<'_>, input: &InputSession) -> i16 {
    let highlight = cx.kernel.sis_highlight.clone();
    if cx.world.data.flagship.crew_enlisted == 0 {
        return 0;
    }
    let bought = purchased_crew(cx.world);
    highlight.pre_update_flash_rect();
    let cost = cx.world.data.game.crew_cost as i32
        - if bought == crate::starbase::shipyard::CREW_EXPENSE_THRESHOLD as i16 {
            2
        } else {
            0
        };
    {
        delta_sis_gauges(cx.kernel, cx.world, -1, 0, cost);
        highlight.post_update_flash_rect();
    };
    let cell = super::sis::capacity::crew_cell(
        &cx.world.data.flagship,
        input.preferences().fonts == crate::ui::settings::OPT_PC,
    )
    .unwrap_or_else(|| panic!("dismissed flagship crew exceeds capacity"));
    let context = uqm_engine::graphics::context::ContextLease::require(
        &cx.kernel.renderer,
        cx.kernel.space_context,
    );
    context.set_foreground(cell.foreground);
    context.draw_point(BLACK, cell.point);
    -1
}
