use uqm_engine::graphics::{
    geometry::Color, geometry::Extent, geometry::Point, geometry::Rect, geometry::TextAlign,
};
const GAMESTR_COUNT: usize = 579;
use super::*;
use uqm_engine::graphics::{
    context::LoadedContext, drawable::ContextFrame, drawable::LoadedDrawable,
};
use uqm_engine::test_support::campaign_display::CampaignDisplay;
use uqm_engine::test_support::conversation_display;
use uqm_engine::Game;

fn rgba(color: Color) -> (u8, u8, u8, u8) {
    (color.r, color.g, color.b, color.a)
}

fn gradient(game: &mut Game) -> LoadedDrawable {
    let drawable = LoadedDrawable::create(&game.kernel.renderer, 8, 1, 1, 6)
        .unwrap_or_else(|| panic!("equipment fixture gradient allocation failed"));
    let first = drawable
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("fixture gradient frame absent"));
    let owner = LoadedContext::create(&game.kernel.renderer, c"equipment gradient fixture");
    let context = owner.lease();
    let first = ContextFrame::retain(&game.kernel.renderer, first);
    for index in 0..6 {
        context.set_frame(first.indexed_frame(index));
        context.fill_rectangle(
            rgb15(31, 31, 31),
            Rect {
                corner: Point { x: 0, y: 0 },
                extent: Extent {
                    width: 1,
                    height: 1,
                },
            },
        );
    }
    context.flush();
    game.kernel.font_grad_frame = drawable
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("fixture gradient frame absent"));
    drawable
}

fn check_equipment(game: &Game, context: &ContextLease, screen: &ContextFrame) {
    let font = game
        .kernel
        .battle_font()
        .unwrap_or_else(|| panic!("fixture battle font absent"));
    let point = font
        .measure(
            b"A",
            Point {
                x: 40,
                y: 227 - 3 * font.leading(),
            },
            TextAlign::Right,
            u16::MAX,
        )
        .rect
        .corner;
    let foreground = rgb15(3, 4, 5);
    context.set_foreground(foreground);
    draw_flagship_stats(&game.kernel, &game.world, (320, 240));
    context.flush();
    assert_eq!(rgba(screen.pixel(point)), rgba(rgb15(31, 31, 31)));
    assert_eq!(rgba(context.foreground()), rgba(foreground));
}

#[test]
#[serial_test::serial]
fn real_sis_and_menu_services_draw_with_retained_resources() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::real_sis_and_menu_services_draw_with_retained_resources"
    )) {
        return;
    }
    let mut game = crate::test_support::native_game();
    let display = CampaignDisplay::install(&mut game).unwrap();
    game.kernel.space_context = game.kernel.status_context;
    game.kernel.screen_context = game.kernel.status_context;
    game.kernel.play_frame = game.kernel.screen;
    game.kernel
        .configuration
        .update_preferences(|preferences| preferences.menu = 2);
    game.kernel
        .install_game_text(uqm_engine::strings::owned_table::LoadedTextTable::fixture(
            vec![b"A\0".to_vec(); GAMESTR_COUNT],
        ));
    let effect = gradient(&mut game);
    let context = ContextLease::require(&game.kernel.renderer, game.kernel.status_context);
    let screen = ContextFrame::retain(&game.kernel.renderer, game.kernel.screen);
    context.set_frame(screen.clone());
    context.clear_clip();
    repair_sis_border(&game.kernel, (320, 240));
    context.flush();
    for (point, color) in [
        (Point { x: 6, y: 9 }, rgb15(16, 16, 16)),
        (Point { x: 249, y: 9 }, rgb15(8, 8, 8)),
        (Point { x: 6, y: 237 }, rgb15(8, 8, 8)),
    ] {
        assert_eq!(rgba(screen.pixel(point)), rgba(color));
    }
    let mut battle = uqm_engine::battle::Battle::new();
    {
        let cx = uqm_engine::battle::Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        crate::ui::menu::draw_campaign_menu(&cx, crate::ui::menu_state::PM_CREW, 0);
        assert_eq!(cx.world.random.seed(), rng_before, "menu draw sampled RNG");
    };
    context.flush();
    assert_eq!(
        rgba(screen.pixel(Point { x: 258, y: 193 })),
        rgba(rgb15(15, 15, 15))
    );
    assert_eq!(
        rgba(screen.pixel(Point { x: 270, y: 196 })),
        rgba(rgb15(10, 10, 31))
    );
    let foreground = rgb15(2, 3, 4);
    context.set_foreground(foreground);
    clear_sis_rect(&game.kernel, &mut game.world, (320, 240), 4);
    context.flush();
    assert_eq!(
        rgba(screen.pixel(Point { x: 270, y: 196 })),
        rgba(rgb15(0, 0, 21))
    );
    assert_eq!(rgba(context.foreground()), rgba(foreground));
    check_equipment(&game, &context, &screen);
    assert_eq!(
        campaign_date(&game.kernel, 1, 9, 2155),
        b"A 09\xc2\xb72155".to_vec()
    );
    check_shipyard_and_menu_flash(&mut game, &mut battle, &context);
    uqm_engine::host::dispatch().clear();
    drop(screen);
    drop(context);
    drop(effect);
    display.finish(game);
}

fn check_shipyard_and_menu_flash(
    game: &mut Game,
    battle: &mut uqm_engine::battle::Battle,
    context: &ContextLease,
) {
    let rect = Rect {
        corner: Point { x: 10, y: 10 },
        extent: Extent {
            width: 5,
            height: 5,
        },
    };
    {
        use crate::ui::shipyard::selection::{dms_set_mode, ModifyMode};
        let input = uqm_engine::input::InputSession::default();
        let mut cx = uqm_engine::battle::Cx::new(battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        for (mode, state, sounds, highlighted) in [
            (ModifyMode::Navigate, 0xf0, (15, 16), true),
            (ModifyMode::Navigate, 11, (15, 16), true),
            (ModifyMode::AddEscort, 0, (15, 16), true),
            (ModifyMode::EditCrew, 0xf0, (3, 48), true),
            (ModifyMode::EditCrew, 11, (3, 48), true),
            (ModifyMode::Exit, 0, (15, 16), false),
        ] {
            dms_set_mode(&mut cx, &input, state, mode);
            assert_eq!(input.menu_sounds(), sounds);
            assert_eq!(
                cx.kernel.sis_highlight.context.borrow().is_some(),
                highlighted
            );
        }
        assert_eq!(
            cx.world.random.seed(),
            rng_before,
            "shipyard selection sampled RNG"
        );
    }
    highlight_rect(&game.kernel, context, rect);
    assert!(game.kernel.sis_highlight.context.borrow().is_some());
    set_menu_flash(&game.kernel, (320, 240), false);
    assert!(game.kernel.sis_highlight.context.borrow().is_none());
    set_menu_flash(&game.kernel, (320, 240), true);
    assert!(game.kernel.sis_highlight.context.borrow().is_some());
    clear_flash(&game.kernel);
    assert!(game.kernel.sis_highlight.context.borrow().is_none());
}

#[test]
#[serial_test::serial]
fn conversation_headers_use_the_campaign_display_resources() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::conversation_headers_use_the_campaign_display_resources"
    )) {
        return;
    }
    let mut game = crate::test_support::native_game();
    let display = conversation_display::ConversationDisplay::install(&mut game).unwrap();
    let frames = LoadedDrawable::create(&game.kernel.renderer, 8, 64, 140, 100).unwrap();
    game.kernel.flag_stat_frame = frames.lease().frame(0).unwrap();
    game.kernel.star_con_font = game.kernel.tiny_font;
    game.kernel.play_frame = game.kernel.screen;
    game.world.story = Some(uqm_engine::state::game_state::StoryState::new());
    game.world.data.flagship.planet_name[..2].copy_from_slice(b"A\0");
    let effect = gradient(&mut game);
    let screen = ContextFrame::retain(&game.kernel.renderer, game.kernel.screen);
    for raw in [
        game.kernel.status_context,
        game.kernel.screen_context,
        game.kernel.space_context,
    ] {
        let context = ContextLease::require(&game.kernel.renderer, raw);
        context.set_frame(screen.clone());
        context.clear_clip();
    }
    let context = ContextLease::require(&game.kernel.renderer, game.kernel.screen_context);
    for title in [None, Some(0)] {
        crate::ui::border::draw_conversation_frame(
            &game.kernel,
            &mut game.world,
            (320, 240),
            title,
        );
        context.flush();
        let glyph = game
            .kernel
            .tiny_font_lease()
            .unwrap()
            .measure(
                b"A",
                Point {
                    x: SIS_TITLE_WIDTH >> 1,
                    y: SIS_TITLE_HEIGHT - 2,
                },
                TextAlign::Center,
                u16::MAX,
            )
            .rect
            .corner;
        let title_point = Point {
            x: (i32::from(SIS_ORG_X) + 320 - 78 - i32::from(SIS_TITLE_BOX_WIDTH) + 1) as i16
                + glyph.x,
            y: SIS_ORG_Y - SIS_TITLE_HEIGHT + glyph.y,
        };
        assert_eq!(rgba(screen.pixel(title_point)), rgba(rgb15(27, 0, 27)));

        assert_eq!(
            rgba(screen.pixel(Point { x: 6, y: 9 })),
            rgba(rgb15(16, 16, 16))
        );
        let space = ContextLease::require(&game.kernel.renderer, game.kernel.space_context);
        assert_eq!(space.clip_rect().corner.x, 7);
        assert_eq!(space.clip_rect().corner.y, 10);
        assert_eq!(space.clip_rect().extent.width, 242);
        assert_eq!(space.clip_rect().extent.height, 227);
    }
    drop(screen);
    drop(context);
    drop(effect);
    drop(frames);
    display.finish(game);
}
