use super::*;
use uqm_engine::world::{generation::Body, planet::NodeInfo, StarId};
use uqm_modes::planets::{generate, solar_system::SolarSystem, solarsys::site::dispatch};

pub(super) fn visit(
    game: &mut Game,
    index: u8,
    run: impl FnOnce(&mut Cx<'_>, &mut Io<'_>, &mut SolarSystem),
) {
    let mut catalog = uqm_modes::planets::tables::STARMAP_ARRAY;
    catalog[0].index = index;
    game.world.set_catalog(std::borrow::Cow::Owned(catalog));
    game.world.current_star = Some(StarId(0));
    let mut solar = SolarSystem::new(&game.world, StarId(0));
    let mut battle = Battle::new();
    let mut cx = Cx::new(
        &mut battle,
        &mut game.world,
        &mut game.kernel,
        uqm_engine::math::random,
    );
    let mut observer = Unobserved;
    run(
        &mut cx,
        &mut Io {
            observer: &mut observer,
        },
        &mut solar,
    );
}

fn group_campaign() -> Game {
    let mut game = campaign();
    let clock = &mut game.world.data.game.game_clock;
    clock.year_index = 2155;
    clock.month_index = 2;
    clock.day_index = 17;
    uqm_modes::navigation::groups::init_group_info(&mut game.world, 1);
    game
}

#[test]
#[serial_test::serial]
fn every_registered_identity_dispatches_layout_moons_and_all_scans_without_story_effects() {
    let mut families = std::collections::BTreeSet::new();
    for index in 0..=MYCON_TRAP_DEFINED {
        let mut game = campaign();
        let before = *game.world.story.as_ref().unwrap().as_bytes();
        visit(&mut game, index, |cx, io, solar| {
            solar.sys.rng.reseed(104729);
            dispatch::invoke(cx, io, solar, |generator, system, site| {
                families.insert(format!("{generator:?}"));
                assert!(generator.generate_planets(system, site), "identity {index}");
                assert!(
                    (1..=9).contains(&system.sun.num_planets),
                    "identity {index}"
                );
                for planet in 0..system.sun.num_planets {
                    assert!(generator.generate_moons(system, planet, site));
                    let body = Body::Planet(planet);
                    generate::calc::analyse_body(system, body);
                    for scan in 0..3 {
                        let mut node = NodeInfo::default();
                        let count = uqm_modes::planets::scan::generate(
                            generator,
                            system,
                            body,
                            u16::MAX,
                            scan,
                            &mut node,
                            site,
                        );
                        assert!(
                            count <= 32,
                            "identity {index}, planet {planet}, scan {scan}: {count}"
                        );
                        for which in 0..count {
                            let returned = uqm_modes::planets::scan::generate(
                                generator, system, body, which, scan, &mut node, site,
                            );
                            assert!(returned <= 32);
                        }
                    }
                }
            });
        });
        assert_eq!(
            game.world.story.as_ref().unwrap().as_bytes(),
            &before,
            "identity {index}"
        );
    }
    assert_eq!(families.len(), 29);
}

#[cfg(feature = "debug-process")]
#[test]
#[serial_test::serial]
fn home_contact_restores_groups_only_without_abort_or_load() {
    use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, CHECK_LOAD};
    use Body::{Moon, Planet};
    let cases = [
        (PKUNK_DEFINED, Planet(0), ship::PKUNK_SHIP, 128),
        (SUPOX_DEFINED, Planet(0), ship::SUPOX_SHIP, 128),
        (DRUUGE_DEFINED, Planet(0), ship::DRUUGE_SHIP, 128),
        (ILWRATH_DEFINED, Planet(0), ship::ILWRATH_SHIP, 128),
        (UTWIG_DEFINED, Planet(0), ship::UTWIG_SHIP, 128),
        (
            BOMB_DEFINED,
            Moon { planet: 5, moon: 1 },
            ship::UTWIG_SHIP,
            64,
        ),
        (MYCON_DEFINED, Planet(0), ship::MYCON_SHIP, 128),
        (SUN_DEVICE_DEFINED, Planet(0), ship::MYCON_SHIP, 64),
        (YEHAT_DEFINED, Planet(0), ship::YEHAT_SHIP, 128),
        (VUX_DEFINED, Planet(0), ship::VUX_SHIP, 128),
        (MAIDENS_DEFINED, Planet(0), ship::VUX_SHIP, 64),
        (ZOQFOT_DEFINED, Planet(0), ship::ZOQFOTPIK_SHIP, 128),
    ];
    for (index, body, race, flags) in cases {
        for interrupt in [0, CHECK_ABORT, CHECK_LOAD] {
            check_contact(index, body, race, flags, interrupt);
        }
    }
}

#[cfg(feature = "debug-process")]
fn check_contact(index: u8, body: Body, race: u8, flags: u32, interrupt: u16) {
    use uqm_engine::world::activity::activity_flags::START_INTERPLANETARY;
    let mut game = group_campaign();
    game.world.set_activity(4 | interrupt);
    let _quiet = game.kernel.diagnostics.suppress_interaction();
    {
        let mut groups = game.world.ip_groups();
        let id = groups.alloc().unwrap_or_else(|| panic!("contact IP group"));
        let group = groups.get_mut(id);
        group.group_id = 7;
        group.race_id = ship::PKUNK_SHIP;
        // Group saving removes departed groups before recording the live queue.
        group.in_system = 1;
        group.sys_loc = 2;
        group.dest_loc = 3;
        groups.put(id);
    }
    visit(&mut game, index, |cx, io, solar| {
        dispatch::invoke(cx, io, solar, |generator, system, site| {
            assert!(generator.generate_orbital(system, body, site));
        });
    });
    assert_eq!(
        game.world.flag(StoryKey::GLOBAL_FLAGS_AND_DATA),
        flags,
        "identity {index}"
    );
    if interrupt == 0 {
        assert_eq!(game.world.activity(), 4);
        assert_eq!(game.world.npc_built_ships_ref().count(), 0);
        let groups = game.world.ip_groups_ref();
        assert_eq!(groups.count(), 1);
        let group = groups.get(groups.head().unwrap_or_else(|| panic!("restored IP group")));
        assert_eq!((group.group_id, group.sys_loc, group.dest_loc), (7, 2, 3));
    } else {
        assert_eq!(game.world.activity(), 4 | interrupt | START_INTERPLANETARY);
        assert_eq!(game.world.ip_groups_ref().count(), 0);
        assert_eq!(race_of_first_npc(&game), race, "identity {index}");
    }
}

#[test]
#[serial_test::serial]
fn samatra_dispatch_keeps_guard_group_and_race_order() {
    for frenzy in [0, 1] {
        let mut game = group_campaign();
        game.world.set_flag(StoryKey::KOHR_AH_FRENZY, frenzy);
        visit(&mut game, SAMATRA_DEFINED, |cx, io, solar| {
            dispatch::invoke(cx, io, solar, |generator, system, site| {
                generator.generate_planets(system, site);
            });
            dispatch::invoke(cx, io, solar, |generator, system, site| {
                assert!(generator.init_npcs(system, site));
            });
        });
        assert_ne!(game.world.word(StoryKey::SAMATRA_GRPOFFS0), 0);
        let groups = game.world.ip_groups_ref();
        let mut next = groups.head();
        let mut actual = Vec::new();
        while let Some(id) = next {
            let group = groups.get(id);
            actual.push((
                group.group_id,
                group.race_id,
                group.dest_loc,
                group.orbit_pos,
            ));
            next = groups.succ(id);
        }
        let (first, second) = if frenzy == 0 {
            (ship::URQUAN_SHIP, ship::BLACK_URQUAN_SHIP)
        } else {
            (ship::BLACK_URQUAN_SHIP, ship::URQUAN_SHIP)
        };
        let angles = [1, 2, 3, 5, 6, 7, 9, 10, 11, 13, 14, 15, 0, 4, 8, 12];
        let expected: Vec<_> = (1u8..=16)
            .zip(angles)
            .map(|(group, angle)| (group, if group <= 12 { first } else { second }, 5, angle))
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(game.world.npc_built_ships_ref().count(), 0);
    }
}
