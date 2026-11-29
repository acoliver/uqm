use super::globals::{init_game_structures, uninit_game_structures};
use std::borrow::Cow;
use uqm_content::ships::catalog;
use uqm_engine::species::Species;
use uqm_engine::{
    battle::{Battle, Cx},
    graphics::{context::LoadedContext, drawable::LoadedDrawable, geometry::Rect},
    strings::owned_table::LoadedTextTable,
    test_support::native_session::{remove_resource, ContentMount},
    Game,
};

fn with_content(test: impl FnOnce(&ContentMount)) {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sc2/content");
    let content = ContentMount::new(&directory);
    content.load_index("uqm.rmp");
    test(&content);
}

fn with_campaign(test: impl FnOnce(&mut Cx<'_>, &ContentMount)) {
    with_content(|content| {
        let mut game = Game::new();
        let screen = LoadedDrawable::create(&game.kernel.renderer, 8, 320, 240, 1).unwrap();
        let status = LoadedContext::create(&game.kernel.renderer, c"admission status");
        let space = LoadedContext::create(&game.kernel.renderer, c"admission space");
        game.kernel.admit_content(content.content());
        let mut battle = Battle::new();
        game.kernel.screen = screen.first_frame();
        game.kernel.status_context = Some(status.context());
        game.kernel.space_context = Some(space.context());
        game.kernel.install_game_text(LoadedTextTable::fixture(vec![
            b"Name\0".to_vec();
            crate::starbase::ids::NAMING_STRING_BASE
                as usize
                + 4
        ]));
        game.world
            .set_catalog(Cow::Borrowed(&crate::planets::tables::STARMAP_ARRAY));
        for species in &Species::ALL[..Species::KohrAh as usize] {
            catalog::load_entry(&mut game.world, &mut game.kernel, *species)
                .unwrap_or_else(|error| panic!("{error}"));
        }
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        test(&mut cx, content);
        uninit_game_structures(&mut cx);
        cx.kernel.release_navigation_graphics();
        catalog::free(cx.world, cx.kernel);
    });
}

#[test]
#[serial_test::serial]
fn missing_misc_never_becomes_ready_on_kernel_retry() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    with_content(|content| {
        assert!(
            LoadedDrawable::load(&renderer, &content.content(), c"graphics.flagshipstatus").is_ok()
        );
        let mut kernel = uqm_engine::Kernel::new();
        kernel.renderer = renderer.clone();
        kernel.admit_content(content.content());
        remove_resource(&mut kernel, "graphics.miscdata");
        assert_eq!(
            kernel
                .load_navigation_graphics(Rect::default())
                .unwrap_err()
                .resource,
            "graphics.miscdata"
        );
        assert_eq!(
            kernel
                .load_navigation_graphics(Rect::default())
                .unwrap_err()
                .resource,
            "graphics.miscdata",
            "retry admitted missing misc"
        );
        assert!(kernel.flag_stat_frame.is_null());
        assert!(kernel.misc_data_frame.is_null());
        assert!(kernel.radar_context.is_none());
    });
}

#[test]
#[serial_test::serial]
fn repaired_misc_is_acquired_on_kernel_retry() {
    with_content(|content| {
        let mut kernel = uqm_engine::Kernel::new();
        kernel.admit_content(content.content());
        remove_resource(&mut kernel, "graphics.miscdata");
        assert_eq!(
            kernel
                .load_navigation_graphics(Rect::default())
                .unwrap_err()
                .resource,
            "graphics.miscdata"
        );
        kernel.admit_content(content.load_index("uqm.rmp"));
        kernel.load_navigation_graphics(Rect::default()).unwrap();
        assert!(!kernel.misc_data_frame.is_null(), "repair was never loaded");
        assert!(!kernel.flag_stat_frame.is_null());
        assert!(kernel.radar_context.is_some());
        kernel.release_navigation_graphics();
        assert!(kernel.misc_data_frame.is_null());
        assert!(kernel.flag_stat_frame.is_null());
    });
}

#[test]
#[serial_test::serial]
fn missing_misc_denies_campaign_and_repaired_retry_starts_it() {
    with_campaign(|cx, content| {
        remove_resource(cx.kernel, "graphics.miscdata");
        assert_eq!(
            init_game_structures(cx).unwrap_err().resource,
            "graphics.miscdata",
            "campaign admitted missing misc"
        );
        assert!(
            init_game_structures(cx).is_err(),
            "unrepaired retry admitted missing misc"
        );
        assert_eq!(cx.world.avail_races_ref().count(), 0);
        assert_eq!(cx.world.activity(), 0);
        assert_eq!(cx.world.built_ships_ref().count(), 0);
        assert!(cx.kernel.play_frame.is_null());
        assert!(cx.kernel.misc_data_frame.is_null());
        cx.kernel.admit_content(content.load_index("uqm.rmp"));
        init_game_structures(cx).unwrap();
        assert!(!cx.kernel.misc_data_frame.is_null());
        assert_eq!(cx.world.built_ships_ref().count(), 1);
    });
}

#[test]
#[serial_test::serial]
fn missing_optional_gradient_allows_campaign_and_second_campaign() {
    with_campaign(|cx, _| {
        remove_resource(cx.kernel, "graphics.fontgradient");
        init_game_structures(cx).unwrap();
        assert!(!cx.kernel.flag_stat_frame.is_null());
        assert!(!cx.kernel.misc_data_frame.is_null());
        assert!(cx.kernel.font_grad_frame.is_null());
        let status = cx.kernel.flag_stat_frame;
        let misc = cx.kernel.misc_data_frame;
        uninit_game_structures(cx);
        assert!(cx.kernel.play_frame.is_null());
        assert_eq!(cx.kernel.flag_stat_frame, status);
        assert_eq!(cx.kernel.misc_data_frame, misc);
        init_game_structures(cx).unwrap();
        assert_eq!(cx.kernel.flag_stat_frame, status);
        assert_eq!(cx.kernel.misc_data_frame, misc);
    });
}
