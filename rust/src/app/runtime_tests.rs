use super::run_campaign;
use crate::mainloop::MainLoopError;
use uqm_content::ships::catalog;
use uqm_engine::species::Species;
use uqm_engine::{
    battle::{Battle, Cx},
    graphics::{context::LoadedContext, drawable::LoadedDrawable},
    observe::Io,
    test_support::native_session::{remove_resource, ContentMount},
    Game,
};

#[test]
#[serial_test::serial]
fn required_navigation_failure_returns_before_clock_events_or_dispatch_and_allows_retry() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../sc2/content");
    let content = ContentMount::new(&directory);
    content.load_index("uqm.rmp");
    let screen = LoadedDrawable::create(&renderer, 8, 320, 240, 1).unwrap();
    let status = LoadedContext::create(&renderer, c"admission status");
    let space = LoadedContext::create(&renderer, c"admission space");
    let mut game = Game::new();
    game.kernel.renderer = renderer.clone();
    game.kernel.admit_content(content.content());
    let mut battle = Battle::new();
    game.kernel.screen = screen.first_frame();
    game.kernel.player_control = [1, 1];
    game.kernel.status_context = Some(status.context());
    game.kernel.space_context = Some(space.context());
    for species in &Species::ALL[..Species::KohrAh as usize] {
        catalog::load_entry(&mut game.world, &mut game.kernel, *species)
            .unwrap_or_else(|error| panic!("{error}"));
    }
    remove_resource(&mut game.kernel, "graphics.miscdata");
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut observer = uqm_engine::observe_port::Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    for ordinal in 1..=2 {
        let error = run_campaign(&mut cx, &mut io, None, ordinal).unwrap_err();
        assert!(
            matches!(error, MainLoopError::Navigation(error) if error.resource == "graphics.miscdata")
        );
        assert_eq!(cx.world.clock.phase.year_index, 0);
        assert!(!cx.world.clock.initialized());
        assert_eq!(cx.world.clock.events_ref().count(), 0);
        assert_eq!(cx.world.activity(), 0);
        assert_eq!(cx.world.built_ships_ref().count(), 0);
        assert!(cx.kernel.player_input.iter().all(Option::is_none));
        assert!(cx.kernel.play_frame.is_null());
        assert!(cx.kernel.misc_data_frame.is_null());
    }
    catalog::free(cx.world, cx.kernel);
}
