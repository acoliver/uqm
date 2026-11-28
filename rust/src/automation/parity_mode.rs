//! Pointer-free campaign fields at mode checkpoints.
use super::parity::Fields;
use super::parity_state::value;
use crate::savegame::types::GlobalState;

pub(super) fn capture(
    fields: &mut Fields,
    world: &uqm_engine::World,
    journal: &mut super::parity::Journal,
) {
    let game = &world.data.game;
    global(
        fields,
        &crate::savegame::runtime::global::capture_global_state(
            game,
            &world.clock.phase,
            world.activity(),
        ),
    );
    value(fields, "mode", "battle_group_ref", game.battle_group_ref);
    story(fields, world.story.as_ref());
    events(fields, &world.clock);
    groups(fields, world, journal);
}

pub(super) fn global(fields: &mut Fields, state: &GlobalState) {
    for (name, number) in [
        ("flags", i64::from(state.glob_flags)),
        ("crew_cost", i64::from(state.crew_cost)),
        ("fuel_cost", i64::from(state.fuel_cost)),
        ("activity", i64::from(state.current_activity)),
        ("clock.day", i64::from(state.clock.day_index)),
        ("clock.month", i64::from(state.clock.month_index)),
        ("clock.year", i64::from(state.clock.year_index)),
        ("clock.tick", i64::from(state.clock.tick_count)),
        ("clock.day_in_ticks", i64::from(state.clock.day_in_ticks)),
        ("autopilot.x", i64::from(state.autopilot.x)),
        ("autopilot.y", i64::from(state.autopilot.y)),
        ("ip_location.x", i64::from(state.ip_location.x)),
        ("ip_location.y", i64::from(state.ip_location.y)),
        ("ship_stamp.x", i64::from(state.ship_stamp_origin.x)),
        ("ship_stamp.y", i64::from(state.ship_stamp_origin.y)),
        ("facing", i64::from(state.ship_facing)),
        ("planet", i64::from(state.ip_planet)),
        ("in_orbit", i64::from(state.in_orbit)),
    ] {
        value(fields, "mode", name, number);
    }
    for (index, amount) in state.module_cost.iter().enumerate() {
        value(fields, "mode", &format!("module_cost.{index}"), amount);
    }
    for (index, amount) in state.element_worth.iter().enumerate() {
        value(fields, "mode", &format!("element_worth.{index}"), amount);
    }
    velocity(fields, state);
}

fn velocity(fields: &mut Fields, state: &GlobalState) {
    value(
        fields,
        "mode",
        "velocity.angle",
        state.velocity.travel_angle,
    );
    for (name, extent) in [
        ("vector", state.velocity.vector),
        ("fract", state.velocity.fract),
        ("error", state.velocity.error),
        ("incr", state.velocity.incr),
    ] {
        value(
            fields,
            "mode.velocity",
            &format!("{name}.width"),
            extent.width,
        );
        value(
            fields,
            "mode.velocity",
            &format!("{name}.height"),
            extent.height,
        );
    }
}

pub(super) fn story(
    fields: &mut Fields,
    state: Option<&uqm_engine::state::game_state::StoryState>,
) {
    match state {
        Some(state) => {
            let bytes = &state.packed();
            value(fields, "mode.story", "initialized", true);
            for (index, byte) in bytes.iter().enumerate() {
                value(fields, "mode.story", &index.to_string(), byte);
            }
        }
        // Recorded fields retain their historical bytes, independently of runtime diagnostics.
        None => value(
            fields,
            "mode.story",
            "unavailable",
            "the game-state singleton is not initialised",
        ),
    }
}

fn events(fields: &mut Fields, clock: &uqm_engine::clock::CampaignCalendar) {
    value(fields, "mode.events", "initialized", clock.initialized());
    if !clock.initialized() {
        return;
    }
    let events = crate::savegame::runtime::events::capture_events(clock)
        .unwrap_or_else(|error| panic!("live event queue: {error}"));
    value(fields, "mode.events", "count", events.len());
    for (index, event) in events.iter().enumerate() {
        let prefix = format!("mode.events.{index}");
        value(fields, &prefix, "day", event.day_index);
        value(fields, &prefix, "month", event.month_index);
        value(fields, &prefix, "year", event.year_index);
        value(fields, &prefix, "function", event.func_index);
    }
}

fn groups(fields: &mut Fields, world: &uqm_engine::World, journal: &mut super::parity::Journal) {
    let groups = world.ip_groups_ref();
    let mut next = groups.head();
    while let Some(id) = next {
        next = groups.succ(id);
        let group = groups.get(id);
        let address = std::ptr::from_ref(group) as usize;
        journal.register_parent(address, format!("group:{}", group.group_id));
        journal.owner(address, -1, u32::from(group.race_id) + 1);
        let prefix = format!("mode.groups.{}", group.group_id);
        for (name, number) in [
            ("counter", i32::from(group.group_counter)),
            ("race", i32::from(group.race_id)),
            ("sys_loc", i32::from(group.sys_loc)),
            ("task", i32::from(group.task)),
            ("in_system", i32::from(group.in_system)),
            ("dest_loc", i32::from(group.dest_loc)),
            ("orbit_pos", i32::from(group.orbit_pos)),
            ("id", i32::from(group.group_id)),
            ("x", i32::from(group.loc.x)),
            ("y", i32::from(group.loc.y)),
        ] {
            value(fields, &prefix, name, number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_fields_include_costs_clock_and_velocity() {
        use crate::savegame::types::{ClockState, Velocity};
        let mut module_cost = [0; crate::savegame::types::NUM_MODULES];
        module_cost[2] = 11;
        let state = GlobalState {
            glob_flags: 0,
            crew_cost: 7,
            fuel_cost: 0,
            module_cost,
            element_worth: Default::default(),
            current_activity: 0,
            clock: ClockState {
                day_index: 0,
                month_index: 0,
                year_index: 0,
                tick_count: -17,
                day_in_ticks: 0,
            },
            autopilot: Default::default(),
            ip_location: Default::default(),
            ship_stamp_origin: Default::default(),
            ship_facing: 0,
            ip_planet: 0,
            in_orbit: 0,
            velocity: Velocity {
                travel_angle: 0,
                vector: Default::default(),
                fract: Default::default(),
                error: Default::default(),
                incr: crate::savegame::types::Extent {
                    width: -31,
                    height: 0,
                },
            },
        };
        let mut fields = Fields::new();
        global(&mut fields, &state);
        assert_eq!(fields["mode.crew_cost"], "7");
        assert_eq!(fields["mode.clock.tick"], "-17");
        assert_eq!(fields["mode.module_cost.2"], "11");
        assert_eq!(fields["mode.velocity.incr.width"], "-31");
    }

    #[test]
    #[serial_test::serial]
    fn story_reports_the_current_state_owner() {
        let mut game = uqm_engine::Game::new();
        let mut fields = Fields::new();
        story(&mut fields, game.world.story.as_ref());
        assert_eq!(
            fields["mode.story.unavailable"],
            "the game-state singleton is not initialised"
        );
        uqm_engine::state::ffi::rust_init_game_state(&mut game.world);
        let mut fields = Fields::new();
        story(&mut fields, game.world.story.as_ref());
        assert_eq!(fields["mode.story.initialized"], "true");
        assert!(fields.contains_key("mode.story.0"));
    }
}
