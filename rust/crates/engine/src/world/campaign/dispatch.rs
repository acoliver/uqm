use super::{self as state_machine, ActivityDecision, BreakAction, GameStateInfo};
use crate::world::activity::ActivityValue;
use crate::{StoryKey, World};

fn state(world: &World) -> GameStateInfo {
    GameStateInfo {
        chmmr_bomb_state: world.story_state(StoryKey::CHMMR_BOMB_STATE) as u8,
        starbase_available: world.story_state(StoryKey::STARBASE_AVAILABLE) as u8,
        global_flags_and_data: world.story_state(StoryKey::GLOBAL_FLAGS_AND_DATA) as u8,
        kohr_ah_killed_all: world.story_state(StoryKey::KOHR_AH_KILLED_ALL) as u8,
        crew_enlisted: world.data.flagship.crew_enlisted,
    }
}

pub fn prepare_dispatch(world: &mut World) -> ActivityDecision {
    let seen = world.activity_snapshot();
    let current = ActivityValue::new(seen.activity());
    let next = ActivityValue::new(world.next_activity);
    world.acknowledge_activity(seen, crate::world::activity::activity_flags::CHECK_LOAD);
    if state_machine::should_zero_velocity(current, next) {
        world.data.game.velocity.zero();
    } else {
        world.set_activity(state_machine::resolve_load_activity(current, next).0);
    }
    let activity = ActivityValue::new(world.activity());
    let decision = state_machine::evaluate(activity, &state(world));
    world.set_activity(state_machine::pre_dispatch_mutate(activity, decision).0);
    decision
}

pub fn complete_encounter(world: &mut World, decision: ActivityDecision) {
    if matches!(
        decision,
        ActivityDecision::InstallBombAtEarth
            | ActivityDecision::VisitStarBase
            | ActivityDecision::RaceCommunication
    ) {
        world.set_activity(
            state_machine::post_encounter_clear(ActivityValue::new(world.activity())).0,
        );
    }
}

pub fn finish_dispatch(world: &mut World) -> BreakAction {
    let returned = world.activity();
    world.last_activity = returned;
    state_machine::check_break(ActivityValue::new(returned), &state(world))
}

#[cfg(test)]
mod tests;
