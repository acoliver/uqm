//! Production dispatch characterization, with modes compiled without cfg(test).
#![forbid(unsafe_code)]

use uqm_engine::battle::Cx;
use uqm_engine::input::frames::{KEY_MENU_RIGHT, KEY_MENU_SELECT};
use uqm_engine::observe::{CheckpointView, Injected, InputView, Observer, Presented};
use uqm_engine::observe_port::planet_side::{
    terminal, FixtureLayout, PlanetSideSnapshot, TripAdmission,
};
use uqm_engine::test_support::native_session::{
    remove_resource, ContentMount, Graphics, NativeInput,
};
use uqm_engine::world::{generation::Body, SisState, StarId};
use uqm_rust::app::Application;

const GENERATION: u64 = 9;
const CHILD: &str = "UQM_U09_TRIP_CHILD";

fn isolate(test: &str) -> bool {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        return false;
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&root).unwrap_or_else(|error| panic!("fixture directory: {error}"));
    let directory =
        tempfile::tempdir_in(root).unwrap_or_else(|error| panic!("fixture tempdir: {error}"));
    let mut child = std::process::Command::new(
        std::env::current_exe().unwrap_or_else(|error| panic!("test executable: {error}")),
    );
    child.args(["--exact", test, "--nocapture", "--test-threads=1"]);
    let output = child
        .current_dir(directory.path())
        .env(CHILD, test)
        .env("HOME", directory.path())
        .env("SDL_VIDEODRIVER", "dummy")
        .env("SDL_AUDIODRIVER", "dummy")
        .env_remove("UQM_CONFIG_DIR")
        .env_remove("UQM_SAVE_DIR")
        .env_remove("UQM_MELEE_DIR")
        .output()
        .unwrap_or_else(|error| panic!("U09 fixture setup: {error:?}"));
    eprint!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "U09 child {}", output.status);
    true
}

#[derive(Default)]
struct DispatchObserver {
    menu: usize,
    scan_inputs: usize,
    inputs: usize,
    admissions: usize,
    before_confirmation: Option<SisState>,
    before_debit: Option<SisState>,
    snapshots: Vec<PlanetSideSnapshot>,
    checkpoints: Vec<String>,
    route: Vec<String>,
}

impl Observer for DispatchObserver {
    fn input_admitted(&mut self, view: &InputView, cx: &mut Cx<'_>) -> Injected {
        if *view == InputView::PlanetSideBegin {
            self.admissions += 1;
            assert_eq!(
                self.admissions, 1,
                "dispatch must invoke the trip exactly once"
            );
            let solar = cx
                .solar_frame
                .as_ref()
                .unwrap_or_else(|| panic!("missing orbit; route={:?}", self.route));
            assert_eq!(solar.generator_index, 1, "Sol generator");
            assert!(solar.in_orbit);
            assert_eq!(solar.selected, Some(Body::Planet(0)));
            // Orbit scan loads life frames only for biological nodes. Mercury
            // must not supply a retained life frame that bypasses catalog loading.
            let mut element = cx.elements().head();
            while let Some(id) = element {
                assert_ne!(cx.element(id).life & 0xff, 2, "Mercury preloaded life");
                element = cx.elements().succ(id);
            }
            self.before_debit = Some(cx.world.data.flagship);
            return Injected {
                planet_side: Some(TripAdmission {
                    generation: GENERATION,
                    fixture: Some(FixtureLayout::CollisionParity),
                }),
                ..Default::default()
            };
        }
        if *view == InputView::BeforeUpdate && !self.snapshots.is_empty() {
            cx.world
                .activity_control()
                .raise_flags(uqm_engine::world::activity::activity_flags::CHECK_ABORT);
            return Injected {
                stop: true,
                ..Default::default()
            };
        }
        if matches!(view, InputView::AfterUpdate(_)) {
            self.inputs += 1;
            let key = match self.menu {
                0 => {
                    // The outer exploration loop admits input before do_ip_flight
                    // enters the resumed orbit and publishes PlanetMenu(1).
                    assert_eq!(self.inputs, 1, "only the initial frame has no menu");
                    let solar = cx
                        .solar_frame
                        .as_ref()
                        .unwrap_or_else(|| panic!("missing orbit; route={:?}", self.route));
                    assert_eq!(solar.generator_index, 1, "Sol generator");
                    assert!(solar.in_orbit);
                    assert_eq!(solar.selected, Some(Body::Planet(0)));
                    assert_eq!(
                        cx.kernel.last_activity,
                        uqm_engine::world::activity::activity_flags::CHECK_LOAD
                    );
                    None
                }
                1 => Some(KEY_MENU_SELECT),
                2 => {
                    self.scan_inputs += 1;
                    Some(if self.scan_inputs == 1 {
                        KEY_MENU_RIGHT
                    } else {
                        KEY_MENU_SELECT
                    })
                }
                4 => {
                    self.before_confirmation = Some(cx.world.data.flagship);
                    Some(KEY_MENU_SELECT)
                }
                other => panic!("unexpected input menu {other}; route={:#?}", self.route),
            };
            // Admit menu input through the real runtime's retained controls,
            // after its native update and before its production frame callback.
            let mut state = uqm_engine::input::frames::InputState::default();
            let key_name = match key {
                Some(KEY_MENU_SELECT) => "Select",
                Some(KEY_MENU_RIGHT) => "Right",
                None => "neutral",
                _ => unreachable!(),
            };
            if let Some(key) = key {
                state.menu[key as usize] = 1;
            }
            let controls = cx.kernel.input_controls();
            controls.clear_menu_state();
            // Both samples must carry the key: advance caches the first sample
            // and computes its pulse, including when gestalt repeat is enabled.
            controls.advance(state, state, uqm_engine::host::now_ticks());
            let entry = format!(
                "AfterUpdate #{} menu={} key={} current={:?} pulsed={:?} checkpoints={:?}",
                self.inputs,
                self.menu,
                key_name,
                controls.current().menu,
                controls.pulsed().menu,
                std::mem::take(&mut self.checkpoints),
            );
            self.route.push(entry);
            assert_eq!(controls.current().menu, state.menu, "admitted menu state");
            assert_eq!(
                controls.pulsed().menu,
                state.menu,
                "fresh admitted menu pulse"
            );
            assert!(
                self.inputs <= 16,
                "landing menu route did not reach the trip; route={:#?}",
                self.route,
            );
        }
        Injected::default()
    }

    fn checkpoint(&mut self, view: &CheckpointView<'_>) {
        let checkpoint = match view {
            CheckpointView::Solar(solar) => format!("Solar(present={})", solar.is_some()),
            _ => format!("{view:?}"),
        };
        self.checkpoints.push(checkpoint);
        match view {
            CheckpointView::PlanetMenu(menu) => self.menu = *menu,
            CheckpointView::PlanetSide(snapshot) => self.snapshots.push((*snapshot).clone()),
            _ => {}
        }
    }

    fn presented(&mut self, _: &mut Presented) {}
}

fn missing_brainbox_dispatch() -> (SisState, SisState, SisState, PlanetSideSnapshot) {
    uqm_platform::install(false);
    let _graphics = Graphics::start();
    let mut application = Application::new(uqm_engine::Game::new(), None);
    application.install_input(Default::default());
    let game = &mut application.game;
    let content_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sc2/content")
        .canonicalize()
        .unwrap_or_else(|error| panic!("U09 fixture setup: {error:?}"));
    let mount = ContentMount::new(&content_root);
    game.kernel.admit_content(mount.load_index("uqm.rmp"));
    remove_resource(&mut game.kernel, "graphics.life.24");
    let runtime = game.kernel.input_runtime();
    let _input = NativeInput::bind(
        runtime.input(),
        &mut mount.bindings.borrow_mut(),
        Some(mount.content_directory()),
        None,
    );
    assert!(game.kernel.open_screen());
    game.kernel
        .load_main_colormap()
        .unwrap_or_else(|error| panic!("U09 fixture setup: {error:?}"));
    assert_eq!(
        uqm_rust::game_init::kernel_abi::init_game_kernel(&mut game.kernel, 4),
        1
    );
    uqm_modes::ui::border::init_siscontexts(&game.kernel, (320, 240));
    game.kernel
        .load_navigation_graphics(uqm_engine::graphics::geometry::Rect {
            corner: uqm_engine::graphics::geometry::Point { x: 257, y: 142 },
            extent: uqm_engine::graphics::geometry::Extent {
                width: 60,
                height: 60,
            },
        })
        .unwrap_or_else(|error| panic!("U09 fixture setup: {error:?}"));
    game.world.reset_game_data();
    uqm_engine::world::new_game::equipment(&mut game.world.data.flagship);
    game.world.data.flagship.crew_enlisted = 20;
    game.world.data.flagship.num_landers = 2;
    game.world.data.flagship.element_amounts = [1, 2, 3, 4, 5, 6, 7, 8];
    game.world.data.flagship.total_element_mass = 36;
    game.world.data.flagship.total_bio_mass = 7;
    game.world.data.game.element_worth = [1, 2, 3, 4, 5, 6, 8, 25];
    game.world.data.game.glob_flags = uqm_engine::world::MUSIC_DISABLED;
    game.world.current_star = Some(StarId(
        game.world
            .catalog()
            .iter()
            .position(|star| star.index == 1)
            .unwrap_or_else(|| panic!("Sol missing from catalog")),
    ));
    // Resume an ordinary Mercury orbit. Exploration still generates Sol,
    // enters the inner system, and loads the real orbit/scan presentation.
    game.world.data.game.ip_planet = 1;
    game.world.data.game.in_orbit = 1;
    game.world.data.game.ship_facing = 1;
    game.world.set_activity(4);
    game.kernel.last_activity = uqm_engine::world::activity::activity_flags::CHECK_LOAD;
    let mut battle = uqm_engine::battle::Battle::new();
    let mut cx = Cx::new(
        &mut battle,
        &mut game.world,
        &mut game.kernel,
        uqm_engine::math::random,
    );
    let parent_calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = parent_calls.clone();
    runtime
        .input()
        .replace_callback(Some(uqm_engine::input::InputFrameHook::new(move |_, _| {
            calls.set(calls.get() + 1)
        })));
    let mut observer = DispatchObserver::default();
    uqm_modes::planets::solarsys::lifecycle::run_explore_solar_sys(
        &mut cx,
        &mut uqm_engine::observe::Io {
            observer: &mut observer,
        },
    );
    let before = parent_calls.get();
    runtime
        .input()
        .callback()
        .unwrap_or_else(|| panic!("resident input owner restored after trip failure"))
        .call(&mut |_| {}, runtime.input().controls());
    assert_eq!(parent_calls.get(), before + 1, "route={:?}", observer.route);
    runtime.input().replace_callback(None);
    let after = cx.world.data.flagship;
    assert_eq!(observer.admissions, 1, "route={:?}", observer.route);
    assert_eq!(
        observer.snapshots.len(),
        1,
        "one terminal, no active controller; route={:?}",
        observer.route
    );
    let snapshot = observer
        .snapshots
        .pop()
        .unwrap_or_else(|| panic!("missing terminal; route={:?}", observer.route));
    let before = observer
        .before_confirmation
        .unwrap_or_else(|| panic!("missing confirmation; route={:?}", observer.route));
    let admitted = observer
        .before_debit
        .unwrap_or_else(|| panic!("missing admission; route={:?}", observer.route));
    uqm_rust::game_init::cleanup::uninit_game_kernel(&mut cx);
    uqm_rust::game_init::cleanup::free_kernel(cx.kernel);
    (before, admitted, after, snapshot)
}

fn observe_failure() -> SisState {
    let (before, admitted, after, snapshot) = missing_brainbox_dispatch();
    let observation = snapshot.observation;
    // ffi::adapter_error_code uses FNV-1a for the operation in last_sound.
    let operation = b"life_frame_missing"
        .iter()
        .fold(2_166_136_261_u32, |hash, byte| {
            (hash ^ u32::from(*byte)).wrapping_mul(16_777_619)
        });
    assert_eq!(before.crew_enlisted, 20);
    assert_eq!(admitted.crew_enlisted, 20);
    assert_eq!(observation.generation, GENERATION);
    assert_eq!(observation.terminal, terminal::ADAPTER_FAILURE);
    assert_eq!(
        observation.last_sound, operation,
        "expected life_frame_missing"
    );
    assert!(!observation.active);
    assert_eq!(observation.frames, 0);
    assert_eq!(observation.phase, 0);
    assert_eq!(before.num_landers, 2);
    assert_eq!(after.num_landers, before.num_landers);
    assert_eq!(after.element_amounts, before.element_amounts);
    assert_eq!(after.total_element_mass, before.total_element_mass);
    assert_eq!(after.total_bio_mass, before.total_bio_mass);
    assert!(
        admitted.fuel_on_board < before.fuel_on_board,
        "real dispatch charged landing fuel"
    );
    assert_eq!(after.fuel_on_board, admitted.fuel_on_board);
    after
}

#[test]
fn fixture_failure_refunds_debited_crew() {
    if isolate("fixture_failure_refunds_debited_crew") {
        return;
    }
    let after = observe_failure();
    assert_eq!(
        after.crew_enlisted, 20,
        "post-debit fixture failure must refund dispatched crew"
    );
}
