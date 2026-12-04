use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use uqm_engine::graphics::{geometry::Extent, geometry::Point, geometry::Rect};
use uqm_engine::{
    battle::{input::InputContext, Battle},
    input::{frames::InputState, Frame, InputControls, InputRuntime},
    observe::{Observer, Unobserved},
    Game,
};

#[derive(Default)]
struct Driver {
    input: InputSession,
    sleeps: RefCell<Vec<u32>>,
    panic_on_run: Cell<bool>,
    yields: Cell<usize>,
}
impl InputRuntime for Driver {
    fn input(&self) -> &InputSession {
        &self.input
    }
    fn observer(&self) -> Box<dyn Observer> {
        Box::new(Unobserved)
    }
    fn yield_poll(&self, _: &mut Cx<'_>) {
        panic!("presentation must not poll callbacks while unbatching")
    }
    fn yield_task(&self, _: &mut Cx<'_>) {
        self.yields.set(self.yields.get() + 1);
    }
    fn sleep(&self, _: &mut Cx<'_>, ticks: u32) {
        self.sleeps.borrow_mut().push(ticks);
    }
    fn sleep_until(&self, _: &mut Cx<'_>, deadline: u32) {
        self.sleeps.borrow_mut().push(deadline);
    }
    fn flush(&self) {}
    fn confirm_exit(&self, _: &mut Cx<'_>) -> bool {
        panic!("unexpected exit confirmation")
    }
    fn update(&self, _: &mut Cx<'_>) {
        panic!("unexpected input update")
    }
    fn battle_input(&self, _: &InputContext) -> u8 {
        panic!("unexpected battle input")
    }
    fn run(&self, cx: &mut Cx<'_>, io: &mut Io<'_>, reset: bool, frame: &mut dyn Frame) {
        assert!(reset);
        assert!(!self.panic_on_run.get(), "presentation fixture unwind");
        assert!(!frame.frame(cx, io));
    }
}

fn pulse(input: &InputControls, key: u32) {
    input.advance(InputState::default(), InputState::default(), 0);
    let mut state = InputState::default();
    state.menu[key as usize] = 1;
    input.advance(state, state, 1);
}

#[test]
#[serial_test::serial]
fn commands_draw_retained_frames_and_preserve_wait_call_skip_and_restore_order() {
    if !uqm_engine::test_support::native_process::own_graphics_process("front_end::intro::render_tests::commands_draw_retained_frames_and_preserve_wait_call_skip_and_restore_order") { return; }
    let mut game = Game::new();
    let fixture =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    let context = ContextLease::require(&game.kernel.renderer, game.kernel.status_context);
    game.kernel.screen_context = game.kernel.status_context;
    context.set_frame(ContextFrame::retain(
        &game.kernel.renderer,
        game.kernel.screen,
    ));
    let screen = Rect {
        corner: Point { x: 0, y: 0 },
        extent: Extent {
            width: 320,
            height: 240,
        },
    };
    context.set_clip(screen);
    context.set_font(&uqm_engine::graphics::font::FontLease::retain(
        &game.kernel.renderer,
        game.kernel.tiny_font.unwrap(),
    ));
    let original_font = context.font_lease().unwrap();

    let driver = Rc::new(Driver::default());
    game.kernel.install_input_runtime(driver.clone());
    let mut battle = Battle::new();
    let mut observer = Unobserved;
    let mut io = Io {
        observer: &mut observer,
    };
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut state = PresentationState::new(
        script::parse(&LoadedTextTable::new(vec![
            b"DIMS 320 240".to_vec(),
            b"TC ff0000".to_vec(),
            b"BATCH".to_vec(),
            b"LINE 2 3 7 3".to_vec(),
            b"UNBATCH".to_vec(),
            b"WAIT 20".to_vec(),
            b"CALL missing.txt".to_vec(),
            b"NOOP".to_vec(),
        ]))
        .0,
        context.clone(),
        false,
        0,
    );
    assert!(matches!(
        commands::advance(&mut cx, &mut io, &mut state),
        commands::Step::Input(true)
    ));
    assert_eq!(state.oper_index, 6);
    assert!(state.time_out_on_skip);
    assert_eq!(driver.yields.get(), 0);
    context.flush();
    let pixel = context.target().pixel(Point { x: 4, y: 3 });
    assert_eq!((pixel.r, pixel.g, pixel.b), (255, 0, 0));
    state.movie_frame = 0;
    state.movie_frame();
    state.movie_frame = -1;
    let movie = LoadedDrawable::create(&cx.kernel.renderer, 2, 2, 2, 2).unwrap();
    context.with_frame(movie.lease().context_frame(1), || {
        context.set_background(crate::ui::rgb15(0, 0, 31));
        context.clear();
    });
    state.frame = Some(movie);
    state.movie_frame = 1;
    state.movie_frame();
    context.flush();
    assert_eq!(context.target().pixel(Point { x: 0, y: 0 }).b, 255);
    state.movie_frame = -1;
    state.text_effect = b'T';
    render::text(
        &state,
        b"A",
        Point { x: 20, y: 20 },
        crate::ui::rgb15(31, 31, 31),
        BLACK_COLOR,
    );
    context.flush();
    assert!((16..24).any(|y| (16..24).any(|x| {
        let pixel = context.target().pixel(Point { x, y });
        (pixel.r, pixel.g, pixel.b) == (255, 255, 255)
    })));
    state.time_out = u32::MAX;
    assert_eq!(admit(&mut cx, &mut io, &mut state), Some(true));
    assert_eq!(*driver.sleeps.borrow(), vec![ONE_SECOND / 84]);
    pulse(&driver.input, KEY_MENU_SELECT);
    assert_eq!(admit(&mut cx, &mut io, &mut state), Some(true));
    assert_eq!((state.time_out, state.movie_frame), (0, -1));
    assert!(
        matches!(commands::advance(&mut cx, &mut io, &mut state), commands::Step::Call(path) if path.as_c_str() == c"missing.txt")
    );
    assert!(matches!(
        commands::advance(&mut cx, &mut io, &mut state),
        commands::Step::Input(false)
    ));
    pulse(&driver.input, KEY_MENU_CANCEL);
    assert_eq!(admit(&mut cx, &mut io, &mut state), Some(false));
    driver.input.clear_menu_state();
    cx.world.set_activity(CHECK_ABORT);
    assert_eq!(admit(&mut cx, &mut io, &mut state), Some(false));
    cx.world.set_activity(0);
    assert!(!show_slides(&mut cx, &mut io, None, false, c"fixture"));
    assert!(show_slides(
        &mut cx,
        &mut io,
        Some(LoadedTextTable::new(vec![b"DIMS 40 20".to_vec()])),
        false,
        c"fixture"
    ));
    assert_eq!(context.clip_rect().extent.width, 320);
    assert_eq!(
        context.font_lease().unwrap().leading(),
        original_font.leading()
    );
    driver.panic_on_run.set(true);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        show_slides(
            &mut cx,
            &mut io,
            Some(LoadedTextTable::new(vec![])),
            false,
            c"fixture",
        );
    }))
    .is_err());
    assert_eq!(context.clip_rect().extent.width, 320);
    assert_eq!(
        context.font_lease().unwrap().leading(),
        original_font.leading()
    );
    drop(state);
    drop(original_font);
    drop(context);
    drop(driver);
    fixture.finish(game);
}

#[test]
#[serial_test::serial]
fn command_matrix_renders_text_transitions_and_retains_generated_sis_frames() {
    if !uqm_engine::test_support::native_process::own_graphics_process("front_end::intro::render_tests::command_matrix_renders_text_transitions_and_retains_generated_sis_frames") { return; }
    let mut game = Game::new();
    let fixture = uqm_engine::test_support::campaign_display::CampaignDisplay::install_prepared(
        &mut game,
        |_| {},
        |game| {
            let context = ContextLease::require(&game.kernel.renderer, game.kernel.status_context);
            game.kernel.screen_context = game.kernel.status_context;
            context.set_frame(ContextFrame::retain(
                &game.kernel.renderer,
                game.kernel.screen,
            ));
            context.set_clip(Rect {
                corner: Point { x: 0, y: 0 },
                extent: Extent {
                    width: 320,
                    height: 240,
                },
            });
            let offscreen = uqm_engine::graphics::context::LoadedContext::create(
                &game.kernel.renderer,
                c"intro SIS fixture",
            );
            game.kernel.off_screen_context = Some(offscreen.context());
            let driver = Rc::new(Driver::default());
            game.kernel.install_input_runtime(driver.clone());
            game.world.data.game.glob_flags = 8;
            game.world.data.flagship.drive_slots[0] = 0;
            game.world.data.flagship.jet_slots[0] = 0;
            game.world.data.flagship.module_slots[0] = 0;
            let mut battle = Battle::new();
            let mut observer = Unobserved;
            let mut io = Io {
                observer: &mut observer,
            };
            let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
            let mut state = PresentationState::new(
                script::parse(&LoadedTextTable::new(vec![
                    b"TVA C".to_vec(),
                    b"TE N".to_vec(),
                    b"TC 00ff00".to_vec(),
                    b"TBC 000000".to_vec(),
                    b"TFC ff0000".to_vec(),
                    b"FONT 0".to_vec(),
                    b"TEXT 10 10 A".to_vec(),
                    b"TFI A".to_vec(),
                    b"TFO".to_vec(),
                    b"SAVEBG".to_vec(),
                    b"CLS".to_vec(),
                    b"RESTBG".to_vec(),
                    b"FONT 9".to_vec(),
                    b"LINE 1".to_vec(),
                    b"MOVIE 0 2 1".to_vec(),
                    b"MOVIE 24 0 1".to_vec(),
                    b"SYNC 20".to_vec(),
                    b"DSYNC 30".to_vec(),
                    b"RESYNC".to_vec(),
                    b"FTW 0".to_vec(),
                    b"FTB 0".to_vec(),
                    b"FTC 0".to_vec(),
                    b"WAIT 20".to_vec(),
                    b"ANI missing.ani".to_vec(),
                    b"DRAW SIS 40 40".to_vec(),
                    b"DRAW".to_vec(),
                    b"MUSIC missing.ogg".to_vec(),
                    b"FONT 0 missing-font".to_vec(),
                    b"TEXT 10 10 A".to_vec(),
                    b"".to_vec(),
                ]))
                .0,
                context.clone(),
                false,
                0,
            );
            state.fonts[0] = uqm_engine::graphics::font::LoadedFont::load(
                &cx.kernel.renderer,
                &cx.kernel.content(),
                c"fixture.tiny",
            )
            .ok();
            assert!(matches!(
                commands::advance(&mut cx, &mut io, &mut state),
                commands::Step::Input(true)
            ));
            assert_eq!(
                (
                    state.movie_frame,
                    state.movie_end_frame,
                    state.interframe_delay
                ),
                (0, 1, 35)
            );
            assert!(state.time_out_on_skip);
            assert!(matches!(
                commands::advance(&mut cx, &mut io, &mut state),
                commands::Step::Input(true)
            ));
            assert_eq!(state.last_sync_time, state.start_time.wrapping_add(16));
            assert!(!state.time_out_on_skip);
            assert!(matches!(
                commands::advance(&mut cx, &mut io, &mut state),
                commands::Step::Input(true)
            ));
            assert_eq!(state.time_out, state.last_sync_time.wrapping_add(25));
            for _ in 0..3 {
                assert!(matches!(
                    commands::advance(&mut cx, &mut io, &mut state),
                    commands::Step::Input(true)
                ));
                assert!(!state.time_out_on_skip);
            }
            assert!(matches!(
                commands::advance(&mut cx, &mut io, &mut state),
                commands::Step::Input(true)
            ));
            assert!(state.time_out_on_skip);
            assert!(matches!(
                commands::advance(&mut cx, &mut io, &mut state),
                commands::Step::Input(false)
            ));
            assert!(state.context.font_lease().is_none());
            assert!(state.sis.is_some());
            context.flush();
            let pixel = context.target().pixel(Point { x: 40, y: 40 });
            assert_eq!((pixel.r, pixel.g, pixel.b), (255, 255, 255));
            render::draw(
                &cx,
                &mut state,
                script::parse_stamp(b"SIS 50 50 256 90").unwrap(),
            );
            context.flush();
            assert_eq!(context.target().pixel(Point { x: 50, y: 50 }).r, 255);
            render::draw(
                &cx,
                &mut state,
                script::parse_stamp(b"SIS 50 50 256 90").unwrap(),
            );
            state.frame = Some(LoadedDrawable::create(&cx.kernel.renderer, 2, 2, 2, 1).unwrap());
            render::draw(
                &cx,
                &mut state,
                script::parse_stamp(b"0 60 60 256 90").unwrap(),
            );
            drop(state);
            drop(context);
            drop(driver);
            game.kernel.off_screen_context = game.kernel.status_context;
        },
    )
    .unwrap();
    fixture.finish(game);
}
