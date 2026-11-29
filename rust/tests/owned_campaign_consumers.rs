#![forbid(unsafe_code)]
use uqm_engine::{Game, World};

#[test]
#[serial_test::serial]
fn starbase_and_probe_setup_use_owned_campaign_storage() {
    let mut game = Game::new();
    {
        let mut fleets = game.world.avail_races();
        for species in 0..24 {
            let id = fleets.alloc().unwrap();
            let fleet = fleets.get_mut(id);
            fleet.species_id = species;
            fleet.allied_state = 1;
            fleet.crew_level = 12;
            fleet.max_crew = 18;
            fleet.max_energy = 20;
            fleets.put(id);
        }
    }
    {
        {
            {
                let fleets = game.world.avail_races_ref();
                assert_eq!(fleets.count(), 24);
                let template = *fleets.get(fleets.at(0).unwrap());
                let mut ships = game.world.built_ships();
                assert_eq!(ships.count(), 0);
                let mut captain = 0;
                let mut name = || {
                    captain += 1;
                    captain
                };
                for slot in [3, 7] {
                    let id = ships.clone_fragment(&template, 0, 1, &mut name).unwrap();
                    ships.get_mut(id).index = slot;
                }
                let first = ships.head().unwrap();
                let second = ships.succ(first).unwrap();
                assert_eq!([ships.get(first).index, ships.get(second).index], [3, 7]);
                for id in [first, second] {
                    assert_eq!(ships.get(id).crew_level, 1);
                    assert_eq!(ships.get(id).max_crew, 18);
                }
                ships.get_mut(first).crew_level = 5;
                assert_eq!(ships.get(first).crew_level, 5);
                ships.remove(first);
                ships.free(first);
                assert!(!ships.contains(first));
                for _ in 1..12 {
                    assert!(ships.clone_fragment(&template, 0, 1, &mut name).is_some());
                }
                assert_eq!(ships.count(), 12);
                assert!(ships.clone_fragment(&template, 0, 1, &mut name).is_none());
                assert_eq!(ships.count(), 12);
            };
            uqm_modes::comm::dispatch::prepare_automation_sol_probe_encounter(&mut game.world)
                .unwrap();
            let first = game.world.npc_built_ships_ref().head().unwrap();
            uqm_modes::comm::dispatch::prepare_automation_sol_probe_encounter(&mut game.world)
                .unwrap();
            {
                let ships = game.world.npc_built_ships_ref();
                assert!(!ships.contains(first));
                assert_eq!(ships.count(), 1);
                let probe = ships.get(ships.head().unwrap());
                assert_eq!(probe.race_id, 23);
                assert_eq!(probe.crew_level, 12);
                assert_eq!(probe.max_crew, 18);
            };
        };
    }
    assert_eq!(game.world.built_ships_ref().count(), 12);
}

#[test]
#[serial_test::serial]
fn clock_helpers_work_with_an_unpublished_world() {
    let mut world = World::new();
    world.clock.init();
    assert!(world.clock.initialized());
    let calendar = &world.clock.phase;
    assert_eq!(
        (
            calendar.year_index,
            calendar.month_index,
            calendar.day_index
        ),
        (2155, 2, 17)
    );
    assert!(!world.clock.is_running());
    world.clock.set_rate(2);
    assert!(world.clock.is_running());
    assert_eq!(world.clock.phase.tick_count, 48);
    assert!(!world.clock.tick());
    world.clock.set_rate(4);
    assert_eq!(world.clock.phase.tick_count, 94);
    world.clock.set_rate(0);
    assert!(!world.clock.is_running());
    assert!(!world.clock.tick());
    world.clock.set_rate(1);
    for _ in 0..23 {
        assert!(!world.clock.tick());
    }
    assert!(world.clock.tick());
    assert_eq!(world.clock.phase.day_index, 18);
    let id = world.clock.events().alloc().unwrap();
    world.clock.events().put(id);
    world.clock.uninit();
    assert!(!world.clock.initialized());
    assert!(!world.clock.events_ref().contains(id));
    assert_eq!(world.clock.phase.tick_count, 0);
    assert_eq!(world.clock.phase.day_in_ticks, 0);
}

#[test]
#[serial_test::serial]
fn scene_star_lookup_uses_the_unpublished_world() {
    use uqm_engine::world::{CStarDesc, CATALOG_LEN};
    let mut world = World::new();
    world.story = Some(uqm_engine::state::game_state::StoryState::new());
    let mut catalog: Box<[CStarDesc; CATALOG_LEN]> = Box::new(
        [CStarDesc {
            star_pt: Default::default(),
            star_type: 0,
            index: 0,
            prefix: 0,
            postfix: 0,
        }; CATALOG_LEN],
    );
    for star in catalog.iter_mut() {
        star.star_pt.y = i16::MAX;
    }
    catalog[0].star_pt.x = 1752;
    catalog[0].star_pt.y = 1450;
    world.set_catalog(std::borrow::Cow::Owned(*catalog));
    let result = uqm_modes::comm::dispatch::place_flagship_at_star(&mut world, (1752, 1450));
    assert_eq!(result, Ok(()));
    assert_eq!(world.current_star, Some(uqm_engine::StarId(0)));
}

#[test]
#[serial_test::serial]
fn rainbow_ordinal_reads_the_unpublished_visit_star() {
    use std::cell::RefCell;
    use uqm_engine::{
        battle::{Battle, Cx},
        observe::{Io, Unobserved},
        world::{CStarDesc, CATALOG_LEN},
        Kernel, StarId,
    };
    use uqm_modes::planets::generate::{host::PlanetSite, rainbow::RAINBOW_DEFINED};
    let mut world = World::new();
    let mut catalog: Box<[CStarDesc; CATALOG_LEN]> = Box::new(
        [CStarDesc {
            star_pt: Default::default(),
            star_type: 0,
            index: 0,
            prefix: 0,
            postfix: 0,
        }; CATALOG_LEN],
    );
    catalog[0].index = RAINBOW_DEFINED;
    catalog[1].index = 9;
    world.set_catalog(std::borrow::Cow::Owned(*catalog));
    world.current_star = Some(StarId(0));
    let mut kernel = Kernel::new();
    let mut battle = Battle::new();
    let game = RefCell::new(Cx::new(&mut battle, &mut world, &mut kernel));
    let mut observer = Unobserved;
    let io = RefCell::new(Io {
        observer: &mut observer,
    });
    let mut pickup = uqm_modes::planet_side::special_effects::PickupContext::NoLander;
    let mut context = game.borrow_mut();
    let mut observe = io.borrow_mut();
    {
        let site = uqm_modes::planets::solarsys::site::Site::new(
            &mut context,
            &mut observe,
            StarId(2),
            RAINBOW_DEFINED,
            false,
            &mut pickup,
            None,
        );
        assert_eq!(site.rainbow_ordinal(), 1);
    }
    assert_eq!(
        context.world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "catalog lookup does not draw randomness"
    );
}
