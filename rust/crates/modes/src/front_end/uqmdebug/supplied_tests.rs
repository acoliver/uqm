use super::*;
use crate::planets::generate::{
    orbits::FIRST_GAS_GIANT, sam::SA_MATRA, special::HIERARCHY_STARBASE,
};
use crate::starbase::ids::{GAMESTR_COUNT, SCAN_STRING_BASE};
use uqm_engine::species::ship::BLACK_URQUAN_SHIP;

const IN_HYPERSPACE: u16 = ActivityKind::InHyperspace as u16;
const IN_INTERPLANETARY: u16 = ActivityKind::InInterplanetary as u16;
use uqm_engine::{
    clock::{CEvent, ARILOU_ENTRANCE_EVENT, ARILOU_EXIT_EVENT, ARILOU_UMGAH_CHECK},
    world::story::StoryState,
    StoryKey, World,
};

#[test]
fn devices_change_only_the_supplied_unpublished_campaign() {
    let mut first = World::new();
    first.story = Some(StoryState::new());
    let mut second = World::new();
    second.story = Some(StoryState::new());
    give_devices(&mut first);
    for key in [StoryKey::UTWIG_BOMB_ON_SHIP, StoryKey::PORTAL_KEY_ON_SHIP] {
        assert_eq!(first.story_state(key), 1);
        assert_eq!(second.story_state(key), 0);
    }
}

#[test]
fn event_output_preserves_legacy_bytes_and_reports_writer_failure() {
    let event = CEvent {
        year_index: 2155,
        month_index: 2,
        day_index: 7,
        func_index: HYPERSPACE_ENCOUNTER_EVENT as u8,
    };
    let mut bytes = Vec::new();
    dump_event(&mut bytes, &event).unwrap();
    assert_eq!(bytes, b"2155/02/07: HYPERSPACE_ENCOUNTER_EVENT\n");
    struct Broken;
    impl std::io::Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(
        dump_event(&mut Broken, &event).unwrap_err().kind(),
        std::io::ErrorKind::BrokenPipe
    );
}

#[test]
fn numeric_labels_are_independent_owned_values() {
    let first = tectonics_string(17);
    let second = tectonics_string(18);
    assert_eq!(first, "17");
    assert_eq!(second, "18");
    assert_eq!(tectonics_string(0), "none");
}

#[test]
fn creature_values_keep_the_low_nibble_and_invalid_sentinel() {
    use crate::planet_side::creatures::{CreatureCatalog, CreatureKind};
    for value in 0..=u8::MAX {
        let expected = CreatureKind::new(value)
            .map(|kind| i32::from(CreatureCatalog::raw_lifedata(kind).1 & 15))
            .unwrap_or(-1);
        assert_eq!(uqm_debug_creature_bio_value(value), expected);
    }
}

#[test]
#[serial_test::serial]
fn diagnostic_text_preserves_raw_bytes_truncation_and_category_output() {
    let mut kernel = Kernel::new();
    let mut strings = vec![b"name\0".to_vec(); GAMESTR_COUNT as usize];
    strings[1] = Vec::new();
    strings[SCAN_STRING_BASE as usize + 4] = [vec![b'x'; 38], vec![0xff, 0]].concat();
    strings[SCAN_STRING_BASE as usize + 54] = b"world\0".to_vec();
    strings[SCAN_STRING_BASE as usize + 55] = b"gas\0".to_vec();
    kernel.install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
        strings,
    ));
    let first = planet_type_string(&kernel, 0);
    assert_eq!(first, [vec![b'x'; 38], vec![0xff]].concat());
    assert_eq!(
        planet_type_string(&kernel, i32::from(FIRST_GAS_GIANT)),
        b"gas"
    );
    assert_eq!(first[38], 0xff);
    let mut out = Vec::new();
    let mut errors = Vec::new();
    dump_strings(&kernel, &mut out, &mut errors).unwrap();
    assert!(errors.is_empty());
    assert!(out.starts_with(b"[ STAR_STRING_BASE + 0 ]  name\n"));
    assert!(out
        .windows(b"[ STAR_STRING_BASE + 1 ]  \n[ STAR_STRING_BASE + 2 ]  name\n".len())
        .any(|bytes| bytes == b"[ STAR_STRING_BASE + 1 ]  \n[ STAR_STRING_BASE + 2 ]  name\n"));
    assert!(out.windows(39).any(|bytes| bytes == first));
    let mut types = Vec::new();
    dump_planet_type(
        &kernel,
        &mut types,
        i32::from(FIRST_GAS_GIANT),
        &crate::planets::tables::PLANET_ARRAY[0],
    )
    .unwrap();
    assert!(types.starts_with(b"gas\n\tType: "));
    assert!(types
        .windows(b"Surface generation algoritm:".len())
        .any(|bytes| bytes == b"Surface generation algoritm:"));
    assert!(types.ends_with(b"\n\n"));
}

#[test]
fn empty_battle_resets_do_not_acquire_a_context_or_apply_an_effect() {
    let mut game = uqm_engine::Game::new();
    game.world.story = Some(StoryState::new());
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    for activity in [0, IN_BATTLE, IN_HYPERSPACE | IN_BATTLE] {
        cx.world.set_activity(activity);
        reset_crew_battle(&mut cx, |_, _, _| panic!("no battle ship"));
        reset_energy_battle(&mut cx, |_, _, _| panic!("no battle ship"));
    }
}

#[test]
fn event_dump_walks_the_supplied_fifo_without_mutating_it() {
    let mut first = World::new();
    first.clock.init();
    let second = World::new();
    for selector in [ARILOU_ENTRANCE_EVENT, ARILOU_EXIT_EVENT] {
        uqm_engine::time::clock_abi::insert_event(&mut first.clock, (2155, 2, 7), selector as u8)
            .unwrap();
    }
    let head = first.clock.events_ref().head();
    let mut bytes = Vec::new();
    dump_events(&first, &mut bytes).unwrap();
    assert_eq!(
        bytes,
        b"2155/02/07: ARILOU_ENTRANCE_EVENT\n2155/02/07: ARILOU_EXIT_EVENT\n"
    );
    assert_eq!(first.clock.events_ref().head(), head);
    let mut bytes = Vec::new();
    dump_events(&second, &mut bytes).unwrap();
    assert!(bytes.is_empty());
}

#[test]
#[serial_test::serial]
fn battle_refills_borrow_the_player_descriptor_and_restore_status_selection() {
    use uqm_engine::battle::{Race, RaceTemplate};
    use uqm_engine::graphics::context::LoadedContext;
    fn descriptor(_: &mut World) -> uqm_engine::battle::RaceDesc {
        RaceTemplate::default().descriptor(&RACE)
    }
    static RACE: Race = Race {
        descriptor,
        preprocess: None,
        postprocess: None,
        init_weapon: None,
        intelligence: None,
        uninit: None,
    };
    let mut game = uqm_engine::Game::new();
    game.world.story = Some(StoryState::new());
    game.world.set_activity(IN_BATTLE);
    game.kernel.reset_ship_capacity(RPG_PLAYER_NUM as usize, 1);
    let status = LoadedContext::create(c"refill status");
    game.kernel.status_context = Some(status.context());
    let previous = LoadedContext::create(c"refill previous");
    let previous_context = previous.lease();
    previous_context.select();
    let ship = {
        let mut ships = game.kernel.ships(RPG_PLAYER_NUM as usize);
        let id = ships.build(1).unwrap();
        ships.ship_id(id)
    };
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let element = cx.alloc_element().unwrap();
    {
        let mut state = cx.element_mut(element);
        state.flags = PLAYER_SHIP;
        state.player = RPG_PLAYER_NUM as i16;
    }
    cx.set_parent(element, Some(ship));
    cx.set_ship_element(ship, Some(element));
    cx.put(element);
    assert_eq!(find_player_ship(&cx, RPG_PLAYER_NUM as i16), Some(ship));
    reset_crew_battle(&mut cx, |_, _, _| panic!("missing descriptor"));
    reset_energy_battle(&mut cx, |_, _, _| panic!("missing descriptor"));
    let stats = descriptor(cx.world);
    cx.attach_descriptor(ship, stats);
    for (crew, energy) in [(0, 0), (19, 8), (20, 10), (22, 12)] {
        {
            let mut stats = cx.race_stats_mut(ship);
            stats.ship_info.crew_level = crew;
            stats.ship_info.max_crew = 20;
            stats.ship_info.energy_level = energy;
            stats.ship_info.max_energy = 10;
        }
        reset_crew_battle(&mut cx, |supplied, id, delta| {
            assert_eq!(id, element);
            assert_eq!(supplied.owner(id), ship);
            assert_eq!(delta, 20 - crew as i16);
            assert_eq!(
                previous_context
                    .selected_context()
                    .unwrap()
                    .diagnostic_name()
                    .as_bytes(),
                b"refill status"
            );
            true
        });
        reset_energy_battle(&mut cx, |_, id, delta| {
            assert_eq!(id, element);
            assert_eq!(delta, 10 - i16::from(energy));
            true
        });
        assert_eq!(
            previous_context
                .selected_context()
                .unwrap()
                .diagnostic_name()
                .as_bytes(),
            b"refill previous"
        );
    }
    drop(status);
}

#[test]
#[serial_test::serial]
fn debug_key_uses_the_supplied_rng_and_real_status_resources() {
    if !uqm_engine::test_support::native_process::own_graphics_process(
        "front_end::uqmdebug::supplied_tests::debug_key_uses_the_supplied_rng_and_real_status_resources",
    ) {
        return;
    }
    use uqm_engine::battle::{frames::FrameSelection, link_queue::ShipPickerResources};
    use uqm_engine::graphics::{drawable::ContextFrame, drawable::LoadedDrawable};
    let mut game = crate::test_support::native_game();
    game.world.story = Some(StoryState::new());
    game.world.set_activity(IN_INTERPLANETARY);
    let display =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    game.kernel.screen_context = game.kernel.status_context;
    game.kernel.space_context = game.kernel.status_context;
    game.kernel
        .install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
            vec![b"A\0".to_vec(); GAMESTR_COUNT as usize],
        ));
    let art = LoadedDrawable::create(8, 64, 140, 100).unwrap();
    let frame = art.lease().frame(0).unwrap();
    game.kernel.flag_stat_frame = frame;
    game.kernel.font_grad_frame = frame;
    let context = ContextLease::require(game.kernel.status_context);
    context.set_frame(ContextFrame::retain(game.kernel.screen));
    for species in 0..=u32::from(BLACK_URQUAN_SHIP) {
        let mut fleets = game.world.avail_races();
        let id = fleets.alloc().unwrap();
        fleets.get_mut(id).species_id = species;
        fleets.put(id);
        game.world.retain_fleet_resources(
            species,
            ShipPickerResources::new(None, FrameSelection::retain(frame)),
        );
    }
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut stream = cx.world.random.clone();
    debug_key_pressed_synchronous(
        &mut cx,
        |_, _, _| panic!("no battle crew effect"),
        |_, _, _| panic!("no battle energy effect"),
    );
    // One captain per distinct race, each named by the next game draw.
    let mut expected: Vec<u8> = (0..12)
        .map(|_| uqm_engine::world::fleet::captain_name(&mut stream))
        .collect();
    assert_eq!(cx.world.random.seed(), stream.seed());
    let ships = cx.world.built_ships_ref();
    assert_eq!(ships.count(), 12);
    let mut named = Vec::new();
    let mut next = ships.head();
    while let Some(id) = next {
        named.push(ships.get(id).captains_name_index);
        next = ships.succ(id);
    }
    named.sort_unstable();
    expected.sort_unstable();
    assert_eq!(named, expected);
    assert_eq!(cx.world.data.flagship.crew_enlisted, 250);
    assert_eq!(cx.world.data.flagship.fuel_on_board, 21_000);
    assert!(cx.kernel.instant_move);
    display.finish(game);
}

#[test]
#[serial_test::serial]
fn event_skip_uses_the_supplied_calendar_and_dispatches_equal_date_events() {
    if !uqm_engine::test_support::native_process::own_graphics_process(
        "front_end::uqmdebug::supplied_tests::event_skip_uses_the_supplied_calendar_and_dispatches_equal_date_events",
    ) {
        return;
    }
    use uqm_engine::graphics::drawable::ContextFrame;
    let mut game = crate::test_support::native_game();
    game.world.story = Some(StoryState::new());
    game.world.set_activity(IN_INTERPLANETARY);
    game.world.clock.init();
    let display =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    let context = ContextLease::require(game.kernel.status_context);
    context.set_frame(ContextFrame::retain(game.kernel.screen));
    let clock = &mut game.world.clock.phase;
    clock.year_index = 2155;
    clock.month_index = 2;
    clock.day_index = 1;
    clock.day_in_ticks = 1;
    clock.tick_count = 1;
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let rng_before = cx.world.random.seed();
    forward_to_next_event(&mut cx, true);
    assert_eq!(cx.world.clock.date(), (2, 1, 2155));
    for (day, selector) in [(2, HYPERSPACE_ENCOUNTER_EVENT), (3, ARILOU_UMGAH_CHECK)] {
        uqm_engine::time::clock_abi::insert_event(
            &mut cx.world.clock,
            (2155, 2, day),
            selector as u8,
        )
        .unwrap();
    }
    forward_to_next_event(&mut cx, true);
    assert_eq!(cx.world.clock.date(), (2, 3, 2155));
    assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
    forward_to_next_event(&mut cx, false);
    assert_eq!(cx.world.clock.date(), (2, 4, 2155));
    let events = cx.world.clock.events_ref();
    assert_eq!(events.count(), 1);
    let head = events.head().unwrap();
    assert_eq!(events.get(head).day_index, 5);
    assert_eq!(
        events.get(head).func_index,
        HYPERSPACE_ENCOUNTER_EVENT as u8
    );
    cx.world.clock.phase.day_in_ticks = 0;
    forward_to_next_event(&mut cx, true);
    assert_eq!(cx.world.clock.date(), (2, 4, 2155));
    assert_eq!(cx.world.clock.events_ref().head(), Some(head));
    assert_eq!(
        cx.world.random.seed(),
        rng_before,
        "interplanetary daily events must not draw encounter RNG"
    );
    display.finish(game);
}

#[test]
#[serial_test::serial]
fn moon_dump_preserves_world_bytes_and_skips_shielded_and_special_scans() {
    use crate::planets::generate::Generator;
    use uqm_engine::{world::generation::SolarSys, world::planet::PlanetInfo, StarId};
    struct NoScans;
    impl Generation for NoScans {
        fn invoke<R>(
            &mut self,
            _: &mut Cx<'_>,
            _: &mut Io<'_>,
            _: &mut SolarSystem,
            _: impl FnOnce(
                &Generator,
                &mut SolarSys<'_>,
                &mut crate::planets::solarsys::site::Site<'_, '_, '_>,
            ) -> R,
        ) -> R {
            panic!("shielded and special moons must not generate resource scans")
        }
    }
    let mut game = uqm_engine::Game::new();
    game.world.set_catalog(std::borrow::Cow::Owned(
        crate::planets::tables::STARMAP_ARRAY,
    ));
    let mut strings = vec![b"name\0".to_vec(); GAMESTR_COUNT as usize];
    strings[SCAN_STRING_BASE as usize + 4] = b"rock\0".to_vec();
    strings[SCAN_STRING_BASE as usize + 54] = b"world\0".to_vec();
    game.kernel
        .install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
            strings,
        ));
    let mut solar = SolarSystem::new(&game.world, StarId(0));
    solar.sys.sun.num_planets = 1;
    solar.sys.planets[0].num_planets = 1;
    solar.enter_inner(0);
    let body = Body::Moon { planet: 0, moon: 0 };
    solar.select_body(body);
    solar.sys.moons[0].data_index = 0x80;
    solar.sys.info.planet_info = PlanetInfo {
        axial_tilt: 7,
        tectonics: 3,
        weather: 2,
        planet_density: 1,
        planet_radius: 100,
        gravity: 101,
        temperature: -8,
        rotation_period: 123,
        atmo_density: 999,
        life_chance: -2,
        planet_to_sun_dist: 789,
        ..PlanetInfo::default()
    };
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let rng_before = cx.world.random.seed();
    let mut observer = uqm_engine::observe::Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    let mut out = Vec::new();
    dump_moon(&mut cx, &mut io, &mut out, &mut solar, body, &mut NoScans).unwrap();
    let mut expected = b"  - Moon a".to_vec();
    expected.extend_from_slice(&[b' '; 31]);
    expected.extend_from_slice(
        concat!(
            "rock world\n",
            "          AxialTilt:  7\n",
            "          Tectonics:  3\n",
            "          Weather:    2\n",
            "          Density:    1\n",
            "          Radius:     100\n",
            "          Gravity:    101\n",
            "          Temp:       -8\n",
            "          Day:        123\n",
            "          Atmosphere: 999\n",
            "          LifeChance: -2\n",
            "          DistToSun:  789\n",
        )
        .as_bytes(),
    );
    assert_eq!(out, expected);
    assert_eq!(
        cx.world.random.seed(),
        rng_before,
        "diagnostic formatting must not consume campaign RNG"
    );
    for (kind, name) in [
        (HIERARCHY_STARBASE, b"StarBase".as_slice()),
        (SA_MATRA, b"Sa-Matra".as_slice()),
    ] {
        solar.sys.moons[0].data_index = kind;
        out.clear();
        dump_moon(&mut cx, &mut io, &mut out, &mut solar, body, &mut NoScans).unwrap();
        let mut expected = b"  - Moon a".to_vec();
        expected.extend_from_slice(&[b' '; 31]);
        expected.extend_from_slice(name);
        expected.push(b'\n');
        assert_eq!(out, expected);
    }
}
