#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};
use uqm_engine::{
    battle::{Battle, Cx},
    graphics::{context::ContextLease, drawable::ContextFrame},
    input::{frames::KEY_ABORT, InputControls},
    observe::{CheckpointView, Injected, InputView, Io, Observer, Presented},
    test_support::{campaign_display::CampaignDisplay, native_process},
    Game,
};

#[derive(Default)]
struct Port(Mutex<Vec<&'static str>>);

impl uqm_modes::input::InputObserver for Port {
    fn observer(self: Arc<Self>) -> Box<dyn Observer> {
        Box::new(Handle(self))
    }

    fn complete_save_capture(&self, _: &mut Cx<'_>) {
        self.0
            .lock()
            .unwrap_or_else(|error| panic!("input observation lock poisoned: {error}"))
            .push("capture");
    }
}

struct Handle(Arc<Port>);
impl Observer for Handle {
    fn input_admitted(&mut self, view: &InputView, _: &mut Cx<'_>) -> Injected {
        self.0
             .0
            .lock()
            .unwrap_or_else(|error| panic!("input observation lock poisoned: {error}"))
            .push(match view {
                InputView::BeforeUpdate => "before",
                InputView::AfterUpdate(0) => "after",
                _ => panic!("unexpected admission {view:?}"),
            });
        Injected::default()
    }

    fn simulation(&mut self, _: &Cx<'_>, boundary: &str) {
        assert_eq!(boundary, "input-loop");
        self.0
             .0
            .lock()
            .unwrap_or_else(|error| panic!("input observation lock poisoned: {error}"))
            .push("complete");
    }

    fn checkpoint(&mut self, _: &CheckpointView<'_>) {}
    fn presented(&mut self, _: &mut Presented) {}
}

#[test]
#[serial_test::serial]
fn installer_retains_observation_through_admission_abort_and_retirement() {
    if !native_process::own_graphics_process(
        "installer_retains_observation_through_admission_abort_and_retirement",
    ) {
        return;
    }
    uqm_engine::host::install_test(true);
    let mut game = Game::new();
    let port = Arc::new(Port::default());
    let weak = Arc::downgrade(&port);
    let controls = InputControls::default();
    uqm_modes::input::install(&mut game.kernel, controls.clone(), Some(port.clone()));
    let runtime = game.kernel.input_runtime();
    let mut observer = runtime.observer();
    let mut battle = Battle::new();
    {
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        cx.run_input(
            &mut Io {
                observer: &mut *observer,
            },
            false,
            |_, _| {
                port.0.lock().unwrap().push("frame");
                false
            },
        );
        assert_eq!(
            *port.0.lock().unwrap(),
            ["before", "capture", "after", "capture", "frame", "complete"]
        );
        port.0.lock().unwrap().clear();
        controls.set_menu_key(KEY_ABORT as usize, true);
        cx.run_input(
            &mut Io {
                observer: &mut *observer,
            },
            false,
            |_, _| panic!("abort admitted a mode frame"),
        );
        assert_eq!(cx.world.activity() & 0x4000, 0x4000);
        assert!(port.0.lock().unwrap().is_empty());
    }
    let duplicate = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        uqm_modes::input::install(&mut game.kernel, Default::default(), None);
    }));
    assert!(duplicate.is_err());
    uqm_engine::input_port::sdl_input::uninit_input(runtime.input(), uqm_engine::host::platform());
    assert_eq!(controls.immediate(), Default::default());
    let retired = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.process_async(&game.kernel.renderer);
    }));
    assert!(retired.is_err(), "retired runtime dispatched async work");
    drop(game);
    drop(runtime);
    drop(port);
    assert!(weak.upgrade().is_some(), "observer handle lost its owner");
    drop(observer);
    assert!(weak.upgrade().is_none());

    let mut unobserved = Game::new();
    uqm_modes::input::install(&mut unobserved.kernel, Default::default(), None);
    let runtime = unobserved.kernel.input_runtime();
    let mut observer = runtime.observer();
    unobserved.with_context(|cx| {
        assert_eq!(
            observer.input_admitted(&InputView::BeforeUpdate, cx),
            Injected::default()
        );
    });
}

#[test]
#[serial_test::serial]
fn exit_confirmation_restores_repeat_and_clears_utility_flags() {
    if !native_process::own_graphics_process(
        "exit_confirmation_restores_repeat_and_clears_utility_flags",
    ) {
        return;
    }
    uqm_engine::host::install_test(true);
    let mut game = Game::new();
    uqm_modes::input::install(&mut game.kernel, Default::default(), None);
    let display = CampaignDisplay::install(&mut game).unwrap();
    game.kernel.screen_context = game.kernel.status_context;
    game.kernel.star_con_font = game.kernel.tiny_font;
    // The confirmation saves the screen area under its box, so the screen
    // context draws into the display's screen frame as it does in a session.
    let screen = ContextLease::require(&game.kernel.renderer, game.kernel.screen_context);
    screen.set_frame(ContextFrame::retain(
        &game.kernel.renderer,
        game.kernel.screen,
    ));
    game.world.set_activity(0x4000);
    let runtime = game.kernel.input_runtime();
    let input = runtime.input();
    uqm_modes::input::set_menu_repeat_delay(input, 13, 39, 13, 1);
    input.set_exit_requested(true);
    input.set_paused(true);
    game.with_context(|cx| {
        // The pre-existing abort ends the real confirmation loop without another key.
        uqm_modes::input::update_input_state(cx, input);
    });
    assert_eq!(input.repeat_config(), (13, 39, 13, true));
    assert!(!input.exit_requested());
    assert!(!input.paused());
    assert_eq!(game.world.activity(), 0x4000);
    drop(screen);
    display.finish(game);
}
