#![forbid(unsafe_code)]
use std::{cell::Cell, rc::Rc};
use uqm_engine::battle::input::InputContext;
use uqm_engine::battle::Battle;
use uqm_engine::battle::Cx;
use uqm_engine::graphics::context::{ContextLease, LoadedContext};
use uqm_engine::graphics::{
    drawable::LoadedDrawable, geometry::Color, geometry::Extent, geometry::Point, geometry::Rect,
    present::GraphicsOptions,
};
use uqm_engine::input::frames::InputState;
use uqm_engine::input::frames::KEY_MENU_RIGHT;
use uqm_engine::input::frames::KEY_MENU_SELECT;
use uqm_engine::input::Frame;
use uqm_engine::input::InputControls;
use uqm_engine::input::InputRuntime;
use uqm_engine::input::InputSession;
use uqm_engine::observe::Io;
use uqm_engine::observe::Observer;
use uqm_engine::observe::Unobserved;
use uqm_engine::test_support::native_probe::frame_pixel as GetFramePixel;
use uqm_engine::world::activity::activity_flags::IN_BATTLE;
use uqm_engine::Game;

struct MenuDriver {
    input: InputSession,
    frames: Cell<usize>,
}

impl InputRuntime for MenuDriver {
    fn input(&self) -> &InputSession {
        &self.input
    }
    fn observer(&self) -> Box<dyn Observer> {
        Box::new(Unobserved)
    }
    fn yield_poll(&self, _: &mut Cx<'_>) {
        panic!("unexpected menu yield")
    }
    fn sleep(&self, _: &mut Cx<'_>, _: u32) {}
    fn sleep_until(&self, _: &mut Cx<'_>, _: u32) {}
    fn flush(&self) {
        self.input.clear_menu_state();
    }
    fn confirm_exit(&self, _: &mut Cx<'_>) -> bool {
        panic!("unexpected exit confirmation")
    }
    fn update(&self, _: &mut Cx<'_>) {
        self.input
            .advance(InputState::default(), InputState::default(), 10000);
    }
    fn battle_input(&self, _: &InputContext) -> u8 {
        panic!("unexpected battle input")
    }
    fn run(&self, cx: &mut Cx<'_>, io: &mut Io<'_>, reset: bool, frame: &mut dyn Frame) {
        assert!(reset);
        let keys = [
            KEY_MENU_RIGHT,
            KEY_MENU_SELECT,
            KEY_MENU_RIGHT,
            KEY_MENU_RIGHT,
            KEY_MENU_RIGHT,
            KEY_MENU_RIGHT,
            KEY_MENU_SELECT,
        ];
        for (index, key) in keys.into_iter().enumerate() {
            let mut pressed = InputState::default();
            pressed.menu[key as usize] = 1;
            self.input
                .advance(pressed, pressed, 1000 * (index as u32 + 1));
            assert_eq!(frame.frame(cx, io), index + 1 != keys.len());
            self.frames.set(index + 1);
        }
        self.update(cx);
    }
}

#[test]
#[serial_test::serial]
fn native_menu_navigates_empty_devices_and_restores_the_retained_display() {
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    std::env::set_var("SDL_VIDEODRIVER", "dummy");
    std::env::set_var("SDL_AUDIODRIVER", "dummy");
    {
        renderer
            .init_graphics(
                uqm_engine::host::platform(),
                1,
                0,
                GraphicsOptions::default(),
                320,
                240,
            )
            .unwrap();
        let contexts: [_; 3] = std::array::from_fn(|_| {
            Some(LoadedContext::create(&renderer, c"hyperspace menu fixture").into_id())
        });
        let [space, status, screen_context] = contexts;
        let drawable = LoadedDrawable::create(&renderer, 8, 320, 240, 1).unwrap();
        let screen = drawable.lease().frame(0).unwrap();
        for context in contexts {
            ContextLease::require(&renderer, context).set_frame(drawable.lease().context_frame(0));
        }
        ContextLease::require(&renderer, status).set_clip(Rect {
            corner: Point { x: 256, y: 0 },
            extent: Extent {
                width: 64,
                height: 240,
            },
        });
        let background = Color {
            r: 9,
            g: 17,
            b: 25,
            a: 255,
        };
        ContextLease::require(&renderer, space).set_background(background);
        let mut game = Game::new();
        game.kernel.renderer = renderer.clone();
        uqm_modes::battle::services::install(&mut game.kernel);
        game.world.story = Some(uqm_engine::world::story::StoryState::new());
        game.world.set_activity(IN_BATTLE);
        game.kernel
            .configuration
            .update_preferences(|preferences| preferences.menu = 0);
        game.kernel.space_context = space;
        game.kernel.status_context = status;
        game.kernel.screen_context = screen_context;
        game.kernel.screen = screen;
        let runtime = Rc::new(MenuDriver {
            input: InputSession::new(InputControls::default(), game.kernel.configuration.clone()),
            frames: Cell::new(0),
        });
        game.kernel.install_input_runtime(runtime.clone());
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        let rng_before = cx.world.random.seed();
        cx.hyperspace_menu();
        assert_eq!(runtime.frames.get(), 7);
        let restored = ContextLease::require(&renderer, space).background(background);
        assert_eq!((restored.r, restored.g, restored.b), (9, 17, 25));
        renderer.flush();
        let radar = GetFramePixel(&renderer, screen, Point { x: 259, y: 173 });
        assert_eq!((radar.r, radar.g, radar.b), (82, 82, 82));
        assert_eq!(cx.world.activity(), IN_BATTLE);
        assert_eq!(cx.world.random.seed(), rng_before, "unexpected menu RNG");
        for context in contexts {
            drop(context.map(|value| LoadedContext::from_id(&renderer, value)));
        }
        drop(drawable);
        game.kernel.renderer.uninit_graphics();
    }
    uqm_engine::host::dispatch().clear();
}
