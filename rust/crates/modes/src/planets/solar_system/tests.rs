#[test]
fn selected_body_names_preserve_sol_moons_and_samatra() {
    let world = world();
    for (index, cases) in [
        (
            1,
            vec![
                (Body::Planet(2), Some(377)),
                (Body::Moon { planet: 2, moon: 0 }, Some(422)),
                (Body::Moon { planet: 2, moon: 1 }, Some(384)),
                (Body::Moon { planet: 4, moon: 3 }, Some(388)),
                (Body::Moon { planet: 5, moon: 0 }, Some(389)),
                (Body::Moon { planet: 7, moon: 0 }, Some(390)),
                (Body::Moon { planet: 1, moon: 0 }, None),
            ],
        ),
        (
            29,
            vec![
                (Body::Moon { planet: 4, moon: 0 }, Some(407)),
                (Body::Planet(4), None),
            ],
        ),
        (0, vec![(Body::Planet(0), None)]),
    ] {
        let star = world
            .catalog()
            .iter()
            .position(|star| star.index == index)
            .unwrap();
        let mut solar = SolarSystem::new(&world, StarId(star));
        assert_eq!(solar.named_body_index(), None);
        for (body, expected) in cases {
            solar.selected = Some(body);
            assert_eq!(solar.named_body_index(), expected);
            let definition = solar.sys.planet_definition(body);
            assert!(std::ptr::eq(
                definition,
                &crate::planets::tables::PLANET_ARRAY
                    [usize::from(solar.sys.body_data_index(body) & 0x7f)]
            ));
        }
    }
}

#[test]
#[serial_test::serial]
fn visit_cleanup_releases_its_images_without_dropping_kernel_resources() {
    use uqm_engine::graphics::drawable::LoadedDrawable;
    use uqm_engine::kernel::solar_resources::SolarResources;
    let mut game = uqm_engine::Game::new();
    let renderer = game.kernel.renderer.clone();
    let image = || {
        LoadedDrawable::create(&renderer, 2, 0, 0, 2)
            .unwrap_or_else(|| panic!("fixture drawable allocation failed"))
    };
    game.world = world();
    game.kernel.solar_presentation.frame_deadline = 47;
    game.kernel.solar_presentation.assets = Some(SolarResources {
        flagship: image(),
        sun: image(),
        sun_palettes: vec![vec![0, 0]],
        orbital_palettes: vec![vec![0, 0]],
        orbital: image(),
        junk: image(),
        music: None,
    });
    let shared = game
        .kernel
        .solar_presentation
        .assets
        .as_ref()
        .unwrap_or_else(|| panic!("fixture resources missing"))
        .flagship
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("fixture frame missing"));
    let mut visit = SolarSystem::new(&game.world, StarId(82));
    visit.stars = Some(image());
    visit.system_image = Some(image());
    let cached = visit
        .system_image
        .as_ref()
        .unwrap_or_else(|| panic!("fixture cache missing"))
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("fixture frame missing"));
    let background = visit
        .stars
        .as_ref()
        .unwrap_or_else(|| panic!("fixture background missing"))
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("fixture frame missing"));
    visit.clear_system_image();
    assert!(visit.system_image.is_none());
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[cached])
    }))
    .is_err());
    assert_eq!(
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[background])[0]
            .frame(0),
        Some(background)
    );
    drop(visit);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[background])
    }))
    .is_err());
    assert_eq!(
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[shared])[0].frame(0),
        Some(shared)
    );
    let second = SolarSystem::new(&game.world, StarId(82));
    assert!(second.stars.is_none());
    assert!(second.system_image.is_none());
    assert_eq!(
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[shared])[0].frame(0),
        Some(shared)
    );
    game.kernel.solar_presentation.assets = None;
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        uqm_engine::graphics::drawable::retain_frames(&game.kernel.renderer, &[shared])
    }))
    .is_err());
    assert_eq!(game.kernel.solar_presentation.frame_deadline, 47);
}

#[test]
fn presentation_coordinates_belong_to_the_supplied_visit() {
    let world = world();
    let mut first = SolarSystem::new(&world, StarId(82));
    let mut second = SolarSystem::new(&world, StarId(82));
    first.coordinates = Some(super::super::solar_coords::SolarCoordinates::new((
        320, 200,
    )));
    second.coordinates = Some(super::super::solar_coords::SolarCoordinates::new((
        640, 360,
    )));
    assert_eq!(first.coordinates().dimensions(), (242, 187));
    assert_eq!(second.coordinates().dimensions(), (562, 347));
}

#[test]
#[should_panic(expected = "solar presentation is not initialized")]
fn presentation_requires_its_admitted_screen() {
    SolarSystem::new(&world(), StarId(82)).coordinates();
}

#[test]
fn zoom_clipping_is_local_to_each_visit() {
    let world = world();
    let mut first = super::SolarSystem::new(&world, uqm_engine::StarId(82));
    let second = super::SolarSystem::new(&world, uqm_engine::StarId(82));
    assert_eq!(first.scale_rect, Default::default());
    first.scale_rect.corner.x = 42;
    assert_eq!(second.scale_rect, Default::default());
}

#[test]
fn scoped_flight_effects_apply_on_both_sides_of_the_input_callback() {
    use super::*;
    use std::cell::Cell;
    use uqm_engine::world::generation::SolarFlight;
    let mut game = uqm_engine::Game::new();
    game.world = world();
    let mut solar = SolarSystem::new(&game.world, StarId(82));
    let independent = SolarSystem::new(&game.world, StarId(82));
    let effects = Cell::new(Some(SolarFlight {
        max_ship_speed: 40,
        turn_wait: 3,
    }));
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    cx.solar_flight = Some(&effects);
    let mut observer = uqm_engine::observe::Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    let mut frame = SolarInput {
        solar: &mut solar,
        step: |cx: &mut Cx<'_>, _: &mut Io<'_>, solar: &mut SolarSystem| {
            assert_eq!((solar.max_ship_speed, solar.turn_wait), (40, 3));
            cx.solar_flight.unwrap().set(Some(SolarFlight {
                max_ship_speed: 64,
                turn_wait: 5,
            }));
            false
        },
    };
    assert!(!frame.frame(&mut cx, &mut io));
    assert!(effects.get().is_none());
    assert_eq!((frame.solar.max_ship_speed, frame.solar.turn_wait), (64, 5));
    assert_eq!((independent.max_ship_speed, independent.turn_wait), (0, 0));
}

use super::*;
use uqm_engine::{world::generation::Body, world::StarId, World};

fn world() -> World {
    let mut world = World::new();
    world.set_catalog(std::borrow::Cow::Borrowed(
        &super::super::tables::STARMAP_ARRAY,
    ));
    world
}

#[test]
#[serial_test::serial]
fn frame_admission_publishes_before_input_and_nested_input_uses_the_copy() {
    use uqm_engine::observe::{Observer, Presented};
    struct Recording {
        solar: Option<uqm_engine::world::generation::SolarSnapshot>,
        admissions: Vec<(i16, bool)>,
    }
    impl Observer for Recording {
        fn input_admitted(
            &mut self,
            _: &InputView,
            _: &mut uqm_engine::battle::Cx<'_>,
        ) -> Injected {
            let snapshot = self.solar.expect("solar checkpoint precedes admission");
            self.admissions
                .push((snapshot.planets[2].display_origin.x, snapshot.in_orbit));
            Injected::default()
        }
        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            if let CheckpointView::Solar(snapshot) = view {
                self.solar = snapshot.copied();
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }
    fn stop(_: &mut Cx<'_>, _: &mut Io<'_>, _: &mut SolarSystem) -> bool {
        false
    }

    let mut game = uqm_engine::Game::new();
    game.world = world();
    game.world.current_star = Some(StarId(82));
    let mut solar = SolarSystem::new(&game.world, StarId(82));
    solar.sys.sun.num_planets = 9;
    solar.sys.planets[2].image.origin.x = 37;
    solar.enter_inner(2);
    solar.enter_orbit(Body::Planet(2));
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut observer = Recording {
        solar: None,
        admissions: Vec::new(),
    };
    {
        let mut io = Io {
            observer: &mut observer,
        };
        let mut frame = SolarInput {
            solar: &mut solar,
            step: stop,
        };
        frame.admit(&mut cx, &mut io, InputView::Nested);
        frame.solar.sys.planets[2].image.origin.x = 90;
        frame.solar.finish_orbit();
        {
            let child = cx.reborrow();
            let snapshot = child
                .solar_frame
                .expect("context loan retains copied frame");
            assert_eq!(snapshot.planets[2].display_origin.x, 37);
            assert!(snapshot.in_orbit);
        }
        assert_eq!(cx.nested_input(&mut io, |_| ()), Some(()));
        frame.admit(&mut cx, &mut io, InputView::Nested);
    }
    assert_eq!(observer.admissions, [(37, true), (37, true), (90, false)]);
    assert_eq!(observer.solar.unwrap().selected, Some(Body::Planet(2)));
}

#[test]
fn required_star_and_generator_remain_fixed_when_campaign_selection_changes() {
    let mut world = world();
    let index = world.catalog()[82].index;
    let system = SolarSystem::new(&world, StarId(82));
    world.current_star = Some(StarId(99));
    assert_eq!(system.star(), StarId(82));
    assert_eq!(system.sys.star_index(), index);
    assert_eq!(system.location(), SystemLocation::Outer);
    assert_eq!(system.selected_body(), None);
}

#[test]
fn inner_and_orbit_transitions_keep_selected_body_and_persistence_key() {
    let world = world();
    let mut system = SolarSystem::new(&world, StarId(82));
    system.sys.sun.num_planets = 9;
    system.sys.planets[2].num_planets = 2;
    system.enter_inner(2);
    assert_eq!(system.location(), SystemLocation::Inner(2));
    assert_eq!(system.selected_body(), Some(Body::Planet(2)));
    assert!(!system.in_orbit());
    let moon = Body::Moon { planet: 2, moon: 1 };
    system.enter_orbit(moon);
    assert!(system.in_orbit());
    assert_eq!(system.selected_body(), Some(moon));
    let location = system.body_location(moon);
    assert_eq!((location.star, location.body), (StarId(82), moon));
    assert_eq!(location.persistence_key(), (82, 2, 2));
    assert_eq!(location.node_key(31), (82, 2, 2, 31));
    assert_eq!(moon.saved_orbit(), 3);
    system.finish_orbit();
    assert_eq!(system.selected_body(), Some(moon));
    assert!(!system.in_orbit());
    system.enter_inner(2);
    assert_eq!(system.selected_body(), Some(Body::Planet(2)));
    system.leave_inner();
    assert_eq!(system.location(), SystemLocation::Outer);
    assert_eq!(system.selected_body(), None);
}

#[test]
fn copied_frame_retains_geometry_and_live_orbit_flag_without_borrowing_the_session() {
    let world = world();
    let mut system = SolarSystem::new(&world, StarId(82));
    system.sys.sun.num_planets = 9;
    system.sys.sun.radius = 8192;
    system.sys.planets[2].num_planets = 1;
    system.sys.planets[2].image.origin.x = 37;
    system.sys.moons[0].data_index = 12;
    system.enter_inner(2);
    let moon = Body::Moon { planet: 2, moon: 0 };
    system.enter_orbit(moon);
    let snapshot = system.snapshot((320, 240));
    let copy = snapshot;
    system.sys.planets[2].image.origin.x = 90;
    system.finish_orbit();
    assert_eq!(snapshot.screen, (320, 240));
    assert_eq!(snapshot.star, StarId(82));
    assert_eq!(copy.planets[2].display_origin.x, 37);
    assert_eq!(copy.moons[0].data_index, 12);
    assert_eq!(copy.inner_planet, Some(2));
    assert_eq!(copy.selected, Some(moon));
    assert!(copy.in_orbit);
    assert!(!copy.in_ip_flight);
    let interrupted = system.snapshot((320, 240));
    assert!(!interrupted.in_orbit);
    assert!(!interrupted.in_ip_flight);
    assert_eq!(interrupted.selected, Some(moon));
}

#[test]
fn orbit_rejects_a_body_from_another_inner_system() {
    let world = world();
    let mut system = SolarSystem::new(&world, StarId(82));
    system.sys.sun.num_planets = 9;
    system.enter_inner(2);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        system.enter_orbit(Body::Planet(3));
    }))
    .is_err());
}
