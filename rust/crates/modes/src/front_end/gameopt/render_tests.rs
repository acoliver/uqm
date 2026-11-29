use super::{picker::PickerState, render::PickerDisplay};
use uqm_engine::graphics::{
    context::ContextLease, context::LoadedContext, drawable::ContextFrame, geometry::Extent,
    geometry::Point, geometry::Rect,
};
use uqm_engine::save::slots::SlotPreview;

#[test]
#[serial_test::serial]
fn prepared_picker_draws_empty_and_populated_pages_without_published_owners() {
    if !uqm_engine::test_support::native_process::own_graphics_process("front_end::gameopt::render_tests::prepared_picker_draws_empty_and_populated_pages_without_published_owners") { return; }
    use uqm_engine::graphics::drawable::LoadedDrawable;
    let mut game = crate::test_support::native_game();
    let fixture =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    game.kernel.space_context = game.kernel.status_context;
    game.kernel.radar_context = game.kernel.status_context;
    game.kernel.star_con_font = game.kernel.tiny_font;
    let frames = LoadedDrawable::create(&game.kernel.renderer, 8, 1, 1, 100).unwrap();
    game.kernel.play_frame = frames.lease().frame(0).unwrap();
    game.kernel.misc_data_frame = game.kernel.play_frame;
    game.kernel.flag_stat_frame = game.kernel.play_frame;
    game.kernel.font_grad_frame = game.kernel.play_frame;
    game.kernel
        .install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
            vec![b"A\0".to_vec(); 600],
        ));
    let target = ContextFrame::retain(&game.kernel.renderer, game.kernel.screen);
    let context = ContextLease::require(&game.kernel.renderer, game.kernel.space_context);
    context.set_frame(target.clone());
    context.set_clip(Rect {
        corner: Point { x: 0, y: 0 },
        extent: Extent {
            width: 320,
            height: 240,
        },
    });
    let source = LoadedContext::create(&game.kernel.renderer, c"picker frame colors");
    let source_context = source.lease();
    for (index, color) in [
        (39, crate::ui::rgb15(31, 0, 0)),
        (40, crate::ui::rgb15(0, 31, 0)),
    ] {
        source_context.set_frame(ContextFrame::retain(
            &game.kernel.renderer,
            frames.lease().frame(index).unwrap(),
        ));
        source_context.set_background(color);
        source_context.clear();
    }
    let display = PickerDisplay::new(&game.kernel);
    let mut state = PickerState::new(std::array::from_fn(|_| SlotPreview::Empty), false, 7);
    display.redraw(&game.kernel, &mut game.world, (320, 240), &state);
    display.header(false);
    display.header(true);
    context.flush();
    let selected = target.pixel(Point { x: 8, y: 186 });
    assert_eq!((selected.r, selected.g, selected.b), (222, 0, 222));
    let unselected = target.pixel(Point { x: 8, y: 160 });
    assert_eq!((unselected.r, unselected.g, unselected.b), (0, 0, 165));
    let mut summary = uqm_save::Summary {
        year_index: 2155,
        month_index: 1,
        day_index: 7,
        activity: 3,
        save_name: uqm_save::SaveName::new(b"A").unwrap(),
        ..Default::default()
    };
    summary.sis.num_landers = 2;
    summary.sis.total_bio_mass = 12;
    summary.sis.element_amounts = [12; 8];
    game.world.data.flagship.num_landers = 9;
    game.world.data.flagship.total_bio_mass = 99;
    for flags in [0, 128] {
        summary.flags = flags;
        state.summary[7] = SlotPreview::Occupied(Box::new(summary.clone()));
        display.redraw(&game.kernel, &mut game.world, (320, 240), &state);
        context.flush();
        assert_eq!(game.world.data.flagship.num_landers, 9);
        assert_eq!(game.world.data.flagship.total_bio_mass, 99);
        assert_eq!(context.clip_rect().extent.width, 320);
        if flags == 128 {
            let left = target.pixel(Point { x: 13, y: 0 });
            let right = target.pixel(Point { x: 21, y: 0 });
            assert_eq!((left.r, left.g, left.b), (255, 0, 0));
            assert_eq!((right.r, right.g, right.b), (0, 255, 0));
        }
    }
    assert_eq!(
        game.world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "a preview without escorts must not consume RNG"
    );
    drop(source_context);
    drop(source);
    drop(display);
    drop(context);
    drop(target);
    drop(frames);
    fixture.finish(game);
}
