use super::*;
use crate::navigation::hyper_units::Geometry;
use uqm_engine::graphics::geometry::Point;
use uqm_engine::species::ship::{HUMAN_SHIP, ORZ_SHIP};

const IN_HYPERSPACE: u16 = ActivityKind::InHyperspace as u16;
const IN_INTERPLANETARY: u16 = ActivityKind::InInterplanetary as u16;

fn world() -> World {
    let mut world = World::new();
    world.clock.init();
    world.story = Some(uqm_engine::world::story::StoryState::new());
    let clock = &mut world.clock.phase;
    clock.year_index = 2155;
    clock.month_index = 2;
    clock.day_index = 17;
    world
}

fn services() -> EventServices {
    EventServices {
        geometry: Geometry::new((320, 240)),
    }
}

fn scheduled(world: &World) -> Vec<(u16, u8, u8, u8)> {
    let queue = world.clock.events_ref();
    let mut id = queue.head();
    let mut events = Vec::new();
    while let Some(current) = id {
        let event = queue.get(current);
        events.push((
            event.year_index,
            event.month_index,
            event.day_index,
            event.func_index,
        ));
        id = queue.succ(current);
    }
    events
}

fn populate_fleets(world: &mut World) {
    let mut fleets = world.avail_races();
    for _ in 0..=YEHAT_REBEL_SHIP {
        let id = fleets.alloc().unwrap();
        fleets.put(id);
    }
}

#[test]
fn initial_events_use_the_supplied_clock_without_sampling_rng() {
    let mut world = world();
    schedule_initial_events(&mut world, &mut services());
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "initial event RNG"
    );
    assert_eq!(world.story_state(StoryKey::SLYLANDRO_MULTIPLIER), 1);
    assert_eq!(
        scheduled(&world),
        [
            (2155, 2, 18, HYPERSPACE_ENCOUNTER_EVENT as u8),
            (2155, 3, 17, ARILOU_ENTRANCE_EVENT as u8),
            (2155, 8, 18, SLYLANDRO_RAMP_UP as u8),
            (
                2155 + YEARS_TO_KOHRAH_VICTORY,
                2,
                17,
                KOHR_AH_VICTORIOUS_EVENT as u8
            ),
        ]
    );
}

#[test]
fn real_dispatch_updates_only_the_supplied_owner_and_schedules_portal_transitions() {
    let mut first = world();
    let second = world();
    let mut services = services();
    dispatch_event(&mut first, &mut services, ARILOU_ENTRANCE_EVENT as u8);
    assert_eq!(first.story_state(StoryKey::ARILOU_SPACE), 1);
    assert_eq!(second.story_state(StoryKey::ARILOU_SPACE), 0);
    assert_eq!(scheduled(&first), [(2155, 2, 20, ARILOU_EXIT_EVENT as u8)]);
    dispatch_event(&mut first, &mut services, ARILOU_EXIT_EVENT as u8);
    assert_eq!(first.story_state(StoryKey::ARILOU_SPACE), 0);
    assert_eq!(
        scheduled(&first)[1],
        (2155, 3, 17, ARILOU_ENTRANCE_EVENT as u8)
    );
    dispatch_event(&mut first, &mut services, ARILOU_UMGAH_CHECK as u8);
    assert_eq!(first.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
    assert_eq!(second.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
    assert_eq!(
        first.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "portal event RNG"
    );
}

#[test]
fn same_date_portal_events_drain_in_scheduling_order() {
    use uqm_engine::time::clock_abi::{dispatch_day_events, schedule_event};

    let mut world = world();
    let mut dispatch = dispatcher((320, 240));
    for selector in [ARILOU_EXIT_EVENT, ARILOU_ENTRANCE_EVENT] {
        schedule_event(
            &mut world,
            &mut dispatch,
            ABSOLUTE_EVENT,
            2,
            17,
            2155,
            selector as u8,
        )
        .queued_id()
        .unwrap();
    }
    dispatch_day_events(&mut world, (2155, 2, 17), &mut dispatch);
    assert_eq!(world.story_state(StoryKey::ARILOU_SPACE), 1);
    assert_eq!(
        scheduled(&world),
        [
            (2155, 2, 20, ARILOU_EXIT_EVENT as u8),
            (2155, 3, 17, ARILOU_ENTRANCE_EVENT as u8),
        ]
    );
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "portal event RNG"
    );
}

#[test]
fn fleet_arrival_dispatches_recursively_before_daily_encounter_work() {
    let mut world = world();
    populate_fleets(&mut world);
    let utwig = world.avail_races_ref().at(usize::from(UTWIG_SHIP)).unwrap();
    let supox = world.avail_races_ref().at(usize::from(SUPOX_SHIP)).unwrap();
    world.avail_races().get_mut(utwig).actual_strength = 200;
    world.avail_races().get_mut(utwig).growth_err_term = 127;
    world.avail_races().get_mut(supox).actual_strength = 200;
    world.avail_races().get_mut(supox).growth_err_term = 127;
    let mut services = services();
    dispatch_event(&mut world, &mut services, ADVANCE_UTWIG_SUPOX_MISSION as u8);
    assert_eq!(world.story_state(StoryKey::UTWIG_SUPOX_MISSION), 1);
    world.avail_races().get_mut(supox).days_left = 1;
    world.avail_races().get_mut(supox).func_index = ADVANCE_UTWIG_SUPOX_MISSION as u8;
    world.avail_races().get_mut(utwig).days_left = 2;
    world.avail_races().get_mut(utwig).growth_err_term = 0;
    dispatch_event(&mut world, &mut services, HYPERSPACE_ENCOUNTER_EVENT as u8);
    assert_eq!(world.story_state(StoryKey::UTWIG_SUPOX_MISSION), 2);
    assert_eq!(world.avail_races_ref().get(supox).actual_strength, 200);
    assert_eq!(world.avail_races_ref().get(utwig).actual_strength, 199);
    assert_eq!(world.avail_races_ref().get(utwig).days_left, 1);
    assert_eq!(scheduled(&world).len(), 2);
    assert_eq!(scheduled(&world)[0].3, HYPERSPACE_ENCOUNTER_EVENT as u8);
    assert_eq!(scheduled(&world)[1].3, ADVANCE_UTWIG_SUPOX_MISSION as u8);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "interplanetary event RNG"
    );
}

#[test]
fn hyperspace_daily_event_uses_the_supplied_geometry_and_rng_stream() {
    let mut world = world();
    populate_fleets(&mut world);
    world.set_activity(IN_HYPERSPACE | IN_BATTLE);
    let geometry = Geometry::new((640, 480));
    world.data.flagship.log_x = geometry.log_x(1000);
    world.data.flagship.log_y = geometry.log_y(2000);
    let first = world.avail_races_ref().at(0).unwrap();
    let orz = world.avail_races_ref().at(usize::from(ORZ_SHIP)).unwrap();
    for id in [first, orz] {
        let mut fleets = world.avail_races();
        let fleet = fleets.get_mut(id);
        fleet.actual_strength = 100;
        fleet.growth_err_term = 127;
        fleet.loc = Point { x: 1000, y: 2000 };
    }
    // The first sphere rolls 19 (inside 20%), the Orz sphere rolls 20.
    let seed = (1..u32::MAX)
        .find(|&seed| {
            let mut stream = uqm_engine::math::RandomContext::with_seed(seed);
            stream.next_random() as u16 % 100 == 19 && stream.next_random() as u16 % 100 == 20
        })
        .unwrap();
    world.random.reseed(seed);
    dispatch_event(
        &mut world,
        &mut EventServices { geometry },
        HYPERSPACE_ENCOUNTER_EVENT as u8,
    );
    let mut expected = uqm_engine::math::RandomContext::with_seed(seed);
    expected.next_random();
    expected.next_random();
    assert_eq!(
        world.random.seed(),
        expected.seed(),
        "exactly the two sphere draws"
    );
    let encounters = world.encounters_ref();
    assert_eq!(encounters.count(), 1);
    assert_eq!(encounters.get(encounters.head().unwrap()).race_id, 0);
    assert_eq!(
        scheduled(&world),
        [(2155, 2, 18, HYPERSPACE_ENCOUNTER_EVENT as u8)]
    );
}

#[test]
fn probe_ramp_down_and_unknown_events_preserve_scheduling_and_wrapping() {
    let mut world = world();
    let mut services = services();
    world.set_story_state(StoryKey::SLYLANDRO_MULTIPLIER, 2);
    dispatch_event(&mut world, &mut services, SLYLANDRO_RAMP_DOWN as u8);
    assert_eq!(world.story_state(StoryKey::SLYLANDRO_MULTIPLIER), 1);
    assert_eq!(
        scheduled(&world),
        [(2155, 3, 12, SLYLANDRO_RAMP_DOWN as u8)]
    );
    dispatch_event(&mut world, &mut services, SLYLANDRO_RAMP_DOWN as u8);
    assert_eq!(world.story_state(StoryKey::SLYLANDRO_MULTIPLIER), 0);
    assert_eq!(scheduled(&world).len(), 1);
    dispatch_event(&mut world, &mut services, u8::MAX);
    assert_eq!(scheduled(&world).len(), 1);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "probe event RNG"
    );
}

#[test]
fn victorious_event_postpones_at_samatra_and_after_the_joint_mission() {
    let mut world = world();
    world.set_catalog(std::borrow::Cow::Borrowed(
        &crate::planets::tables::STARMAP_ARRAY,
    ));
    let samatra = world
        .catalog()
        .iter()
        .position(|star| u32::from(star.index) == u32::from(SAMATRA_DEFINED))
        .unwrap();
    world.current_star = Some(uqm_engine::world::StarId(samatra));
    world.set_activity(IN_INTERPLANETARY);
    let mut services = services();
    dispatch_event(&mut world, &mut services, KOHR_AH_VICTORIOUS_EVENT as u8);
    assert_eq!(
        scheduled(&world),
        [(2155, 2, 24, KOHR_AH_GENOCIDE_EVENT as u8)]
    );
    world.current_star = None;
    world.set_story_state(StoryKey::UTWIG_SUPOX_MISSION, 1);
    dispatch_event(&mut world, &mut services, KOHR_AH_VICTORIOUS_EVENT as u8);
    assert_eq!(
        scheduled(&world)[1],
        (2156, 2, 17, KOHR_AH_GENOCIDE_EVENT as u8)
    );
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "victory event RNG"
    );
}

#[test]
fn genocide_prioritizes_druuge_and_ends_the_campaign_after_reaching_sol() {
    let mut world = world();
    populate_fleets(&mut world);
    for (race, strength, x, y) in [
        (BLACK_URQUAN_SHIP, 100, 1000, 1000),
        (HUMAN_SHIP, 50, 1001, 1000),
        (DRUUGE_SHIP, 40, 2000, 1000),
    ] {
        let id = world.avail_races_ref().at(race as usize).unwrap();
        let mut fleets = world.avail_races();
        let fleet = fleets.get_mut(id);
        fleet.actual_strength = strength;
        fleet.loc = Point { x, y };
    }
    let mut services = services();
    dispatch_event(&mut world, &mut services, KOHR_AH_GENOCIDE_EVENT as u8);
    let black = world
        .avail_races_ref()
        .at(usize::from(BLACK_URQUAN_SHIP))
        .unwrap();
    let fleets = world.avail_races_ref();
    let fleet = fleets.get(black);
    assert_eq!(
        (fleet.dest_loc.x, fleet.dest_loc.y, fleet.days_left),
        (2000, 1000, 6)
    );
    assert_eq!(world.story_state(StoryKey::KOHR_AH_FRENZY), 1);
    let mut fleets = world.avail_races();
    let mut id = fleets.head();
    while let Some(current) = id {
        id = fleets.succ(current);
        fleets.get_mut(current).actual_strength = 0;
    }
    fleets.get_mut(black).loc = Point { x: SOL_X, y: SOL_Y };
    world.set_activity(IN_HYPERSPACE | IN_BATTLE);
    dispatch_event(&mut world, &mut services, KOHR_AH_GENOCIDE_EVENT as u8);
    assert_eq!(world.activity() & IN_BATTLE, 0);
    assert_eq!(world.data.flagship.crew_enlisted, u16::MAX);
    assert_eq!(world.story_state(StoryKey::KOHR_AH_KILLED_ALL), 1);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "genocide event RNG"
    );
}

#[test]
fn thraddash_arrival_runs_the_immediate_ilwrath_callback_before_returning() {
    let mut world = world();
    populate_fleets(&mut world);
    let ilwrath = world
        .avail_races_ref()
        .at(usize::from(ILWRATH_SHIP))
        .unwrap();
    let thraddash = world
        .avail_races_ref()
        .at(usize::from(THRADDASH_SHIP))
        .unwrap();
    world.avail_races().get_mut(ilwrath).actual_strength = 200;
    world.avail_races().get_mut(ilwrath).loc = Point {
        x: (2500 + 2535) / 2,
        y: (8070 + 8358) / 2,
    };
    world.set_story_state(StoryKey::THRADD_MISSION, 3);
    world.set_story_state(StoryKey::ILWRATH_FIGHT_THRADDASH, 1);
    dispatch_event(&mut world, &mut services(), ADVANCE_THRADD_MISSION as u8);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "recursive event RNG"
    );
    assert_eq!(world.story_state(StoryKey::THRADD_MISSION), 4);
    for id in [ilwrath, thraddash] {
        let fleets = world.avail_races_ref();
        let fleet = fleets.get(id);
        assert_eq!(fleet.actual_strength, 0);
        assert_eq!(fleet.allied_state, DEAD_GUY);
    }
    assert!(scheduled(&world).is_empty());
}

#[test]
fn pkunk_departure_pause_and_absorption_keep_their_event_order() {
    let mut world = world();
    populate_fleets(&mut world);
    let pkunk = world.avail_races_ref().at(usize::from(PKUNK_SHIP)).unwrap();
    world.avail_races().get_mut(pkunk).actual_strength = 100;
    world.avail_races().get_mut(pkunk).days_left = 10;
    let mut services = services();
    dispatch_event(&mut world, &mut services, ADVANCE_PKUNK_MISSION as u8);
    let fleets = world.avail_races_ref();
    let fleet = fleets.get(pkunk);
    assert_eq!(
        (
            fleet.dest_loc.x,
            fleet.dest_loc.y,
            fleet.days_left,
            fleet.func_index
        ),
        (4970, 400, 172, ADVANCE_PKUNK_MISSION as u8)
    );
    assert_eq!(world.story_state(StoryKey::PKUNK_MISSION), 1);
    assert_eq!(world.story_state(StoryKey::PKUNK_ON_THE_MOVE), 1);
    world.set_story_state(StoryKey::PKUNK_MISSION, 2);
    world.avail_races().get_mut(pkunk).days_left = 0;
    world.avail_races().get_mut(pkunk).loc = Point { x: 502, y: 401 };
    dispatch_event(&mut world, &mut services, ADVANCE_PKUNK_MISSION as u8);
    assert_eq!(world.story_state(StoryKey::PKUNK_MISSION), 2);
    assert_eq!(world.story_state(StoryKey::PKUNK_ON_THE_MOVE), 0);
    assert_eq!(
        scheduled(&world),
        [(2155, 5, 17, ADVANCE_PKUNK_MISSION as u8)]
    );
    world.set_story_state(StoryKey::PKUNK_MISSION, 3);
    dispatch_event(&mut world, &mut services, ADVANCE_PKUNK_MISSION as u8);
    assert_eq!(world.story_state(StoryKey::PKUNK_MISSION), 4);
    assert_eq!(world.story_state(StoryKey::YEHAT_ABSORBED_PKUNK), 1);
    assert_eq!(world.avail_races_ref().get(pkunk).actual_strength, 0);
    assert_eq!(world.avail_races_ref().get(pkunk).allied_state, DEAD_GUY);
    assert_eq!(scheduled(&world).len(), 1);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "Pkunk event RNG"
    );
}

#[test]
fn mycon_arrival_schedules_losses_before_the_return_destination() {
    let mut world = world();
    populate_fleets(&mut world);
    let mycon = world.avail_races_ref().at(usize::from(MYCON_SHIP)).unwrap();
    world.avail_races().get_mut(mycon).actual_strength = 100;
    let mut services = services();
    dispatch_event(&mut world, &mut services, ADVANCE_MYCON_MISSION as u8);
    let fleets = world.avail_races_ref();
    let fleet = fleets.get(mycon);
    assert_eq!(
        (
            fleet.dest_loc.x,
            fleet.dest_loc.y,
            fleet.days_left,
            fleet.func_index
        ),
        (6858, 577, 30, ADVANCE_MYCON_MISSION as u8)
    );
    world.avail_races().get_mut(mycon).loc = Point { x: 6858, y: 577 };
    dispatch_event(&mut world, &mut services, ADVANCE_MYCON_MISSION as u8);
    assert_eq!(
        scheduled(&world),
        [(2155, 3, 3, ADVANCE_MYCON_MISSION as u8)]
    );
    let fleets = world.avail_races_ref();
    let fleet = fleets.get(mycon);
    assert_eq!(
        (
            fleet.growth as i8,
            fleet.growth_fract,
            fleet.growth_err_term
        ),
        (-3, 146, 127)
    );
    dispatch_event(&mut world, &mut services, ADVANCE_MYCON_MISSION as u8);
    let fleets = world.avail_races_ref();
    let fleet = fleets.get(mycon);
    assert_eq!(
        (
            fleet.dest_loc.x,
            fleet.dest_loc.y,
            fleet.days_left,
            fleet.func_index
        ),
        (6392, 2200, 30, u8::MAX)
    );
    assert_eq!((fleet.growth, fleet.growth_fract), (0, 0));
    assert_eq!(world.story_state(StoryKey::MYCON_KNOW_AMBUSH), 1);
    assert_eq!(scheduled(&world).len(), 1);
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "Mycon event RNG"
    );
}

#[test]
fn arilou_open_and_close_keep_their_dates_and_story_through_save_restore() {
    let mut original = world();
    dispatch_event(&mut original, &mut services(), ARILOU_ENTRANCE_EVENT as u8);
    let captured = uqm_engine::save::capture_runtime(
        &original.data.game,
        original.activity(),
        &original.story,
        &original.clock,
    )
    .unwrap();
    let mut restored = world();
    uqm_engine::save::restore_runtime(
        &mut restored.data.game,
        &mut restored.story,
        &captured.global,
        &captured.game_state,
        &captured.events,
        &mut restored.clock,
    )
    .unwrap();
    assert_eq!(restored.story_state(StoryKey::ARILOU_SPACE), 1);
    assert_eq!(restored.clock.phase, original.clock.phase);
    assert_eq!(
        scheduled(&restored),
        [(2155, 2, 20, ARILOU_EXIT_EVENT as u8)]
    );
    restored.clock.phase.day_index = 20;
    uqm_engine::time::clock_abi::dispatch_day_events(
        &mut restored,
        (2155, 2, 20),
        dispatcher((320, 240)),
    );
    assert_eq!(restored.story_state(StoryKey::ARILOU_SPACE), 0);
    assert_eq!(
        scheduled(&restored),
        [(2155, 3, 17, ARILOU_ENTRANCE_EVENT as u8)]
    );
    assert_eq!(original.story_state(StoryKey::ARILOU_SPACE), 1);
    assert_eq!(
        scheduled(&original),
        [(2155, 2, 20, ARILOU_EXIT_EVENT as u8)]
    );
    assert_eq!(
        original.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "portal persistence must not draw RNG"
    );
    assert_eq!(
        restored.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "portal persistence must not draw RNG"
    );
}
