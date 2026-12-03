//! Battle entry, ordered input processing, and frame scheduling from `battle.c`.

use crate::battle::ai::NETWORK_CONTROL;
use crate::battle::context_access::ContextOps;
use crate::supermelee::native::protocol::Driver;

const BATTLE_LEFT: u8 = 1 << 0;
const BATTLE_RIGHT: u8 = 1 << 1;
const BATTLE_THRUST: u8 = 1 << 2;
const BATTLE_WEAPON: u8 = 1 << 3;
const BATTLE_SPECIAL: u8 = 1 << 4;

/// The C interval is truncated to engine ticks before applying battle speed.
pub const fn frame_interval(ticks_per_second: u32, battle_speed: u8) -> Option<u32> {
    if battle_speed == u8::MAX {
        None
    } else {
        Some((ticks_per_second / 24) / (battle_speed as u32 + 1))
    }
}

pub fn battle_input_order(player_control: &[u8; 2], network_control: u8) -> [usize; 2] {
    let mut order = [0; 2];
    let mut i = 0;
    for (side, control) in player_control.iter().enumerate() {
        if control & network_control == 0 {
            order[i] = side;
            i += 1;
        }
    }
    for (side, control) in player_control.iter().enumerate() {
        if control & network_control != 0 {
            order[i] = side;
            i += 1;
        }
    }
    order
}

pub fn ship_input(input: u8, crew: u16) -> u8 {
    if crew == 0 {
        return 0;
    }
    let mut state = 0;
    if input & BATTLE_LEFT != 0 {
        state |= uqm_engine::battle::ai_constants::LEFT as u8;
    } else if input & BATTLE_RIGHT != 0 {
        state |= uqm_engine::battle::ai_constants::RIGHT as u8;
    }
    for (battle, ship) in [
        (BATTLE_THRUST, uqm_engine::battle::ai_constants::THRUST),
        (BATTLE_WEAPON, uqm_engine::battle::ai_constants::WEAPON),
        (BATTLE_SPECIAL, uqm_engine::battle::ai_constants::SPECIAL),
    ] {
        if input & battle != 0 {
            state |= ship as u8;
        }
    }
    state
}

fn run_away_allowed(world: &uqm_engine::World) -> bool {
    use uqm_engine::StoryKey;
    (world.activity() as u8 == uqm_engine::world::activity::activity_kinds::IN_ENCOUNTER as u8
        || world.activity() as u8 == uqm_engine::battle::flags::IN_LAST_BATTLE as u8)
        && world.story_state(StoryKey::STARBASE_AVAILABLE) != 0
        && world.story_state(StoryKey::BOMB_CARRIER) == 0
}

fn seed(
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
    domain: u32,
    fallback: u32,
) -> u32 {
    io.observer
        .input_admitted(
            &uqm_engine::observe::InputView::Seed { domain, fallback },
            cx,
        )
        .seed
        .unwrap_or(fallback)
}

fn reset_observation(io: &mut uqm_engine::observe::Io<'_>) {
    io.observer
        .checkpoint(&uqm_engine::observe::CheckpointView::BattleReset);
}

fn advance_observation(cx: &uqm_engine::battle::Cx<'_>, io: &mut uqm_engine::observe::Io<'_>) {
    io.observer
        .checkpoint(&uqm_engine::observe::CheckpointView::BattleAdvanced);
    io.observer.simulation(cx, "battle");
}

fn reset_aborted_melee(
    driver: &mut Driver<'_, '_, '_>,
    reset: impl FnOnce(&mut Driver<'_, '_, '_>),
) {
    use uqm_engine::world::activity::activity_flags::CHECK_ABORT;
    let seen = driver.context().world.activity_snapshot();
    reset(driver);
    // The reset handles this abort; a newer request from its callbacks must survive.
    let world = &mut *driver.context().world;
    world.acknowledge_activity(seen, CHECK_ABORT);
    world.set_activity(world.activity() & !CHECK_ABORT);
}

pub(crate) mod engine {
    use super::*;
    use crate::battle::netplay::CrcState as crc_State;
    use crate::battle::tactrans_native::{flee_preprocess, reset_winner, stop_ditty};
    use std::rc::Rc;
    use uqm_engine::battle::ai_constants::MAX_SHIP_MASS;
    use uqm_engine::battle::flags::{
        APPEARING, FINITE_LIFE, NORMAL_LIFE, SHIP_AT_MAX_SPEED, SHIP_BEYOND_MAX_SPEED,
        STAMPFILL_PRIMITIVE,
    };
    use uqm_engine::battle::net::{BattleNet, NetState};
    use uqm_engine::battle::services::Arena;
    use uqm_engine::battle::Cx;

    use crate::supermelee::netplay::crc::{crc_finish, crc_init};
    use crate::supermelee::netplay::{ResetReason, CHECKSUM_INTERVAL};
    use uqm_engine::battle::ElementHook;
    use uqm_engine::battle::STAMP_PRIMITIVE;
    use uqm_engine::graphics::geometry::Color;
    use uqm_engine::graphics::geometry::Extent;
    use uqm_engine::graphics::geometry::Point;
    use uqm_engine::graphics::geometry::Rect;
    use uqm_engine::sound::heart_ffi::stop_sound;
    use uqm_engine::time::counter_abi::ONE_SECOND;
    use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, CHECK_LOAD, IN_BATTLE};
    use uqm_engine::world::activity::activity_kinds::SUPER_MELEE;
    const SIS_ORG_X: u32 = 7;
    const SIS_ORG_Y: u32 = 10;

    const BATTLE_ESCAPE: u8 = 1 << 5;

    // gfx_common.h SCALE enum starts with the stepped scaler.
    pub const SCALE_STEP: i32 = 0;

    use crate::battle::process_native::engine::{draw_queue, init_display_list, update_queue};
    use uqm_engine::observe::Io;

    pub const fn rgb15(r: u8, g: u8, b: u8) -> Color {
        Color {
            r: (r << 3) | (r >> 2),
            g: (g << 3) | (g >> 2),
            b: (b << 3) | (b >> 2),
            a: 255,
        }
    }

    fn run_away(
        cx: &mut uqm_engine::battle::Cx<'_>,
        io: &mut Io<'_>,
        ship: uqm_engine::battle::ShipId,
    ) {
        let e = cx.ship_element(ship);
        let state = cx.element(e);
        if cx.primitive_style(e).kind == STAMP_PRIMITIVE
            && state.life == NORMAL_LIFE as u16
            && state.flags & FINITE_LIFE as u16 == 0
            && state.mass != (MAX_SHIP_MASS * 10) as u8
            && state.flags & APPEARING as u16 == 0
        {
            cx.b.counters[0] = cx.b.counters[0].wrapping_sub(1);
            cx.element_mut(e).turn = 3;
            cx.element_mut(e).thrust = 4;
            cx.element_mut(e).color_cycle = 0;
            cx.element_mut(e).pre = Some(ElementHook::new(
                "battle::tactrans_native::flee_preprocess",
                flee_preprocess,
            ));
            cx.element_mut(e).mass = (MAX_SHIP_MASS * 10) as u8;
            // SAFETY: the legacy velocity record admits the zero state.
            cx.element_mut(e).velocity = crate::battle::velocity::VelocityDesc::default();
            cx.ship_state_mut(ship).status &= !((SHIP_AT_MAX_SPEED | SHIP_BEYOND_MAX_SPEED) as u16);
            cx.primitive_style_mut(e).color = rgb15(0x0b, 0, 0);
            cx.primitive_style_mut(e).kind = STAMPFILL_PRIMITIVE;
            cx.ship_state_mut(ship).input = 0;
            {
                io.observer
                    .checkpoint(&uqm_engine::observe::CheckpointView::ShipEscaped);
            };
        }
    }

    fn process_input(driver: &mut Driver<'_, '_, '_>, net: &dyn BattleNet, order: [usize; 2]) {
        net.poll(driver);
        let can_run = run_away_allowed(driver.context().world);
        for side in order {
            let mut next = driver.context().first_ship(side);
            while let Some(ship) = next {
                let cx = driver.context();
                next = cx.next_ship(ship);
                if cx.optional_ship_element(ship).is_none() {
                    continue;
                }
                cx.ship_state_mut(ship).control = cx.kernel.player_control[side];
                let context = cx.kernel.player_input[side]
                    .clone()
                    .unwrap_or_else(|| panic!("missing player input"));
                let mut input = match context.source() {
                    uqm_engine::battle::input::InputSource::Human => {
                        cx.human_input(context.player())
                    }
                    uqm_engine::battle::input::InputSource::Computer => {
                        crate::battle::context_access::ai_legacy::computer_intelligence(
                            cx,
                            context.player(),
                            Some(ship),
                        )
                    }
                    uqm_engine::battle::input::InputSource::Network(_) => {
                        let activity = cx.world.activity_control();
                        context.network().remote_input(side, &activity, driver)
                    }
                };
                let cx = driver.context();
                if cx.kernel.player_control[side] & NETWORK_CONTROL == 0 {
                    let activity = cx.world.activity_control();
                    input = net.local_input(side, input, &activity, driver);
                }
                let (cx, io) = driver.parts();
                cx.ship_state_mut(ship).input =
                    ship_input(input, cx.race_stats(ship).ship_info.crew_level);
                if cx.race_stats(ship).ship_info.crew_level != 0
                    && can_run
                    && side == 0
                    && input & BATTLE_ESCAPE != 0
                {
                    run_away(cx, io, ship);
                }
            }
        }
        net.flush(driver);
        let world = &mut *driver.context().world;
        if world.activity() & (CHECK_LOAD | CHECK_ABORT) != 0 {
            world.set_activity(world.activity() & !IN_BATTLE);
        }
    }

    pub(crate) fn battle_song(
        kernel: &mut uqm_engine::Kernel,
        world: &uqm_engine::World,
        play: bool,
    ) {
        if kernel.battle_music.is_none() {
            let resource = if world.in_hyper_space() {
                c"music.hyperspace"
            } else if world.in_quasi_space() {
                c"music.quasispace"
            } else {
                c"music.battle"
            };
            kernel.battle_music =
                uqm_engine::sound::resource_types::LoadedMusic::load(&kernel.content(), resource)
                    .ok();
        }
        if play {
            crate::ui::settings::play_loaded_music(world, kernel.battle_music.as_ref(), 1, 1);
        }
    }

    pub fn free_battle_song(kernel: &mut uqm_engine::Kernel) {
        kernel.battle_music = None;
    }

    type FrameCallback = fn(&mut Cx<'_>, &mut Io<'_>);

    pub enum MatchAdmission {
        Campaign(Option<FrameCallback>),
        Melee(Rc<dyn BattleNet>),
    }

    /// Owns the ordered queue pass and the state of the admitted run. Flight
    /// uses a retained background and no match protocol or ship settlement.
    pub struct RunningBattle<Run> {
        run: Run,
        clear_space: bool,
    }

    impl<Run> RunningBattle<Run> {
        pub fn advance(&mut self, cx: &mut Cx<'_>) {
            update_queue(cx);
            draw_queue(cx, self.clear_space);
        }
    }

    impl RunningBattle<()> {
        /// The parity fixture supplies its own arena and drives the same queue pass.
        pub fn fixture_queue() -> Self {
            Self {
                run: (),
                clear_space: false,
            }
        }
    }

    pub(crate) struct Flight {
        deadline: u32,
    }

    impl RunningBattle<Flight> {
        pub(crate) fn start_flight(cx: &mut Cx<'_>) -> Self {
            init_display_list(
                cx,
                cx.kernel.configuration.preferences().melee_scale == SCALE_STEP,
            );
            Self {
                run: Flight {
                    deadline: cx.kernel.solar_presentation.frame_deadline,
                },
                clear_space: false,
            }
        }

        pub(crate) fn pace_flight(&mut self, cx: &mut Cx<'_>) {
            let runtime = cx.kernel.input_runtime();
            runtime.sleep_until(cx, self.run.deadline);
            self.run.deadline = runtime.input().now().0.wrapping_add(ONE_SECOND / 30);
        }

        pub(crate) fn finish_flight(self, cx: &mut Cx<'_>) {
            // Leave elements in place until the next mode resets the shared storage.
            cx.kernel.solar_presentation.frame_deadline = self.run.deadline;
        }
    }

    pub struct Match {
        net: Rc<dyn BattleNet>,
        callback: Option<FrameCallback>,
        first_time: bool,
        next_time: u32,
    }

    fn lockstep_input(driver: &mut Driver<'_, '_, '_>, net: &dyn BattleNet, frame: u32) {
        let cx = driver.context();
        if net.peer_count() > 0 && frame.is_multiple_of(CHECKSUM_INTERVAL as u32) {
            let mut state = crc_State::new();
            crc_init(&mut state);
            crate::supermelee::netplay::checksum::crc_process_game_state(cx, &mut state);
            net.record_checksum(frame, crc_finish(&state), driver);
        }
        let order = battle_input_order(&driver.context().kernel.player_control, NETWORK_CONTROL);
        process_input(driver, net, order);
        if net.peer_count() > 0 {
            let delay = net.input_delay();
            let world = &mut *driver.context().world;
            if frame as usize >= delay
                && (frame as usize - delay).is_multiple_of(CHECKSUM_INTERVAL)
                && world.activity() & CHECK_ABORT == 0
                && !net.verify_checksum((frame as usize - delay) as u32)
            {
                world.set_activity(world.activity() | CHECK_ABORT);
                net.reset(ResetReason::SyncLoss as u32, driver);
            }
        }
    }

    impl RunningBattle<Match> {
        fn frame(&mut self, driver: &mut Driver<'_, '_, '_>) -> bool {
            driver
                .context()
                .kernel
                .input_controls()
                .set_menu_sounds(0, 0);
            let frame = self.run.net.frame();
            lockstep_input(driver, self.run.net.as_ref(), frame);
            let (cx, io) = driver.parts();
            let context = uqm_engine::graphics::context::ContextLease::require(
                &cx.kernel.renderer,
                cx.kernel.space_context,
            );
            let (width, height) = cx.screen_dimensions();
            let rect = Rect {
                corner: Point {
                    x: SIS_ORG_X as i16,
                    y: SIS_ORG_Y as i16,
                },
                extent: Extent {
                    width: (width - 78) as i16,
                    height: (height - 13) as i16,
                },
            };
            if self.run.first_time {
                context.transition_source(Some(rect));
            }
            context.with_batch(|| {
                if let Some(callback) = self.run.callback {
                    callback(cx, io);
                }
                self.advance(cx);
                if self.run.first_time {
                    self.run.first_time = false;
                    context.transition(cx.kernel.input_runtime().input(), Some(rect));
                }
            });
            if cx.world.activity() & IN_BATTLE == 0
                || cx.world.activity() & (CHECK_ABORT | CHECK_LOAD) != 0
            {
                return false;
            }
            match frame_interval(ONE_SECOND, (cx.b.nth_frame >> 8) as u8) {
                None => cx.kernel.input_runtime().yield_poll(cx),
                Some(interval) => {
                    cx.kernel
                        .input_runtime()
                        .sleep_until(cx, self.run.next_time.wrapping_add(interval));
                    self.run.next_time = cx.kernel.input_runtime().input().now().0;
                }
            }
            if cx.world.activity() & IN_BATTLE == 0 {
                return false;
            }
            complete_observed_frame(cx, io);
            self.run.net.set_frame(frame.wrapping_add(1));
            true
        }
    }

    fn complete_observed_frame(cx: &mut uqm_engine::battle::Cx<'_>, io: &mut Io<'_>) {
        uqm_engine::observe::battle::observe_tick(
            cx,
            io,
            uqm_engine::observe::battle::BattlePhase::Advanced,
        );
        advance_observation(cx, io);
    }

    fn select_all_ships(cx: &mut uqm_engine::battle::Cx<'_>, arena: Arena) -> bool {
        let controls = cx.kernel.player_control;
        if arena == Arena::Hyperspace {
            return crate::battle::ship_native::engine::next_star_ship(cx, None, 0);
        }
        if controls[0] & NETWORK_CONTROL != 0 && controls[1] & NETWORK_CONTROL != 0 {
            uqm_engine::log_abi::log_message(
                uqm_engine::logging::LogLevel::Error,
                "Only one side at a time can be network controlled.\n",
            );
            return false;
        }
        crate::battle::ship_native::initial_star_ships(cx)
    }

    fn finish_battle(cx: &mut uqm_engine::battle::Cx<'_>, stop_audio: bool) {
        if stop_audio {
            stop_ditty(cx.kernel);
            crate::ui::settings::stop_battle_music();
            stop_sound();
        }
        cx.finish_battle();
    }

    /// Campaign battles always reseed (time fallback); melee keeps the
    /// `current` stream position unless a nonzero seed was admitted.
    fn battle_seed(
        activity: u8,
        campaign_domain: u32,
        current: u32,
        now: u32,
        seed_value: impl FnOnce(u32, u32) -> u32,
    ) -> u32 {
        if activity != SUPER_MELEE as u8 {
            seed_value(campaign_domain, now)
        } else {
            match seed_value(2, 0) {
                0 => current,
                admitted => admitted,
            }
        }
    }

    impl RunningBattle<Match> {
        /// Instant victory admits no arena and leaves side 0 as the survivor.
        pub fn run_match(cx: &mut Cx<'_>, io: &mut Io<'_>, admission: MatchAdmission) {
            cx.b.initialize(cx.kernel);
            let (net, callback) = match admission {
                MatchAdmission::Campaign(callback) => (
                    crate::supermelee::netplay::NetplaySession::default().battle_net(),
                    callback,
                ),
                MatchAdmission::Melee(net) => (net, None),
            };
            assert!(cx.b.net.is_none(), "battle already owns a session");
            // Ship hooks and nested pickers use the same session through Cx.
            cx.b.net = Some(Rc::downgrade(&net));
            let mut running = Self {
                run: Match {
                    net,
                    callback,
                    first_time: false,
                    next_time: 0,
                },
                clear_space: true,
            };
            let mut driver = Driver::battle(cx, io);
            let (cx, io) = driver.parts();
            let activity = cx.world.activity() as u8;
            let current = cx.world.random.seed();
            let now = cx.kernel.input_runtime().input().now().0;
            let installed = battle_seed(activity, 4, current, now, |domain, fallback| {
                seed(cx, io, domain, fallback)
            });
            cx.world.random.reseed(installed);
            battle_song(cx.kernel, cx.world, false);
            let ships = cx.kernel.ship_lifecycle();
            let mut arena = (ships.init)(cx);
            if cx.kernel.instant_victory != 0 {
                arena = None;
                cx.b.counters = [1, 0];
                cx.kernel.instant_victory = 0;
            }
            if let Some(arena) = arena {
                running.play_arena(&mut driver, arena);
            }
            let cx = driver.context();
            finish_battle(cx, arena.is_some());
            (ships.uninit)(cx);
            free_battle_song(cx.kernel);
            cx.b.net = None;
        }

        fn play_arena(&mut self, driver: &mut Driver<'_, '_, '_>, arena: Arena) {
            let (cx, io) = driver.parts();
            cx.world.set_activity(cx.world.activity() | IN_BATTLE);
            cx.b.counters = std::array::from_fn(|side| cx.kernel.ships(side).count() as u8);
            reset_observation(io);
            if cx.kernel.configuration.preferences().melee_scale != SCALE_STEP {
                uqm_engine::graphics::context::ContextLease::require(
                    &cx.kernel.renderer,
                    cx.kernel.space_context,
                )
                .scale_mode(cx.kernel.configuration.preferences().melee_scale);
            }
            self.run.net.begin();
            reset_winner(cx.kernel);
            let ready = if select_all_ships(cx, arena) {
                battle_song(cx.kernel, cx.world, true);
                self.run.net.init_end_frames();
                self.run.net.negotiate(true, NetState::InBattle, driver)
            } else {
                false
            };
            let world = &mut *driver.context().world;
            if ready {
                self.run.first_time = world.in_hqspace();
                driver.run_input(|frame| self.frame(frame));
            } else {
                world.set_activity(world.activity() | CHECK_ABORT);
            }
            if driver.context().world.activity() as u8 == SUPER_MELEE as u8 {
                if driver.context().world.activity() & CHECK_ABORT != 0 {
                    reset_aborted_melee(driver, |driver| {
                        self.run.net.wait_reset(NetState::InSetup, driver);
                    });
                } else {
                    crate::supermelee::native::battle_picker::live::melee_game_over(
                        driver,
                        self.run.net.as_ref(),
                    );
                }
            }
            self.run.net.finish();
        }
    }
}

pub(crate) use engine::Flight;
pub use engine::{free_battle_song, Match, MatchAdmission, RunningBattle};

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    use uqm_engine::battle::Cx;
    use uqm_engine::observe::{CheckpointView, Injected, InputView, Io, Observer, Presented};

    fn with_context(body: impl FnOnce(&mut Cx<'_>)) {
        let mut game = uqm_engine::Game::new();
        let mut battle = uqm_engine::battle::Battle::new();
        body(&mut Cx::new(&mut battle, &mut game.world, &mut game.kernel));
    }

    #[derive(Debug, PartialEq)]
    enum Observed {
        Fallback,
        Seed(u32, u32),
        Reset,
        Advanced,
        Simulated,
    }

    struct Recording {
        events: Rc<RefCell<Vec<Observed>>>,
        seed: Option<u32>,
    }

    impl Observer for Recording {
        fn input_admitted(&mut self, view: &InputView, _: &mut Cx<'_>) -> Injected {
            let InputView::Seed { domain, fallback } = *view else {
                panic!("unexpected input {view:?}");
            };
            self.events
                .borrow_mut()
                .push(Observed::Seed(domain, fallback));
            Injected {
                seed: self.seed,
                stop: false,
                planet_side: None,
                comm_response: None,
            }
        }

        fn simulation(&mut self, _: &Cx<'_>, boundary: &str) {
            assert_eq!(boundary, "battle");
            self.events.borrow_mut().push(Observed::Simulated);
        }

        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            self.events.borrow_mut().push(match view {
                CheckpointView::BattleReset => Observed::Reset,
                CheckpointView::BattleAdvanced => Observed::Advanced,
                _ => panic!("unexpected checkpoint {view:?}"),
            });
        }

        fn presented(&mut self, _: &mut Presented) {
            panic!("unexpected presentation");
        }
    }

    #[test]
    fn supplied_seed_observer_keeps_domains_and_eager_fallback_order() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut observer = Recording {
            events: events.clone(),
            seed: Some(17),
        };
        with_context(|cx| {
            let mut io = Io {
                observer: &mut observer,
            };
            assert_eq!(
                seed(cx, &mut io, 4, {
                    events.borrow_mut().push(Observed::Fallback);
                    123
                }),
                17
            );
            assert_eq!(seed(cx, &mut io, 2, 0), 17);
            observer.seed = None;
            let mut io = Io {
                observer: &mut observer,
            };
            assert_eq!(seed(cx, &mut io, 4, 456), 456);
            assert_eq!(seed(cx, &mut io, 2, 0), 0);
        });
        assert_eq!(
            *events.borrow(),
            [
                Observed::Fallback,
                Observed::Seed(4, 123),
                Observed::Seed(2, 0),
                Observed::Seed(4, 456),
                Observed::Seed(2, 0),
            ]
        );
    }

    #[test]
    fn retained_battle_observer_sees_reset_then_each_advance_before_its_simulation() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut observer = Recording {
            events: events.clone(),
            seed: None,
        };
        with_context(|cx| {
            let mut io = Io {
                observer: &mut observer,
            };
            reset_observation(&mut io);
            advance_observation(cx, &mut io);
            advance_observation(cx, &mut io);
        });
        assert_eq!(
            *events.borrow(),
            [
                Observed::Reset,
                Observed::Advanced,
                Observed::Simulated,
                Observed::Advanced,
                Observed::Simulated
            ]
        );
    }

    #[test]
    fn melee_reset_consumes_the_handled_abort_before_returning_to_setup() {
        use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, IN_BATTLE};
        for signaled in [false, true] {
            with_context(|cx| {
                cx.world.set_activity(IN_BATTLE);
                if signaled {
                    cx.world.activity_control().raise_flags(CHECK_ABORT);
                } else {
                    cx.world.set_activity(IN_BATTLE | CHECK_ABORT);
                }
                let mut observer = uqm_engine::observe::Unobserved;
                let mut io = Io {
                    observer: &mut observer,
                };
                reset_aborted_melee(&mut Driver::battle(cx, &mut io), |driver| {
                    assert_eq!(driver.context().world.activity(), IN_BATTLE | CHECK_ABORT);
                });
                assert_eq!(cx.world.activity(), IN_BATTLE);
                cx.world.set_activity(0);
                assert_eq!(cx.world.activity(), 0);
            });
        }
    }

    #[test]
    fn melee_reset_preserves_a_stop_raised_during_the_reset_callback() {
        use uqm_engine::world::activity::activity_flags::{CHECK_ABORT, CHECK_LOAD, IN_BATTLE};
        with_context(|cx| {
            cx.world.set_activity(IN_BATTLE);
            let signal = cx.world.activity_control();
            signal.raise_flags(CHECK_ABORT);
            let mut observer = uqm_engine::observe::Unobserved;
            let mut io = Io {
                observer: &mut observer,
            };
            reset_aborted_melee(&mut Driver::battle(cx, &mut io), |_| {
                std::thread::scope(|scope| {
                    scope.spawn(|| signal.raise_flags(CHECK_ABORT | CHECK_LOAD));
                });
            });
            assert_eq!(cx.world.activity(), IN_BATTLE | CHECK_ABORT | CHECK_LOAD);
            cx.world.set_activity(0);
            assert_eq!(cx.world.activity(), CHECK_ABORT | CHECK_LOAD);
        });
    }

    #[test]
    fn retreat_permission_uses_the_supplied_world_and_low_activity_byte() {
        use uqm_engine::{StoryKey, World};
        let mut world = World::new();
        world.story = Some(uqm_engine::state::game_state::StoryState::new());
        for activity in 0..=4 {
            for flags in [
                0,
                uqm_engine::world::activity::activity_flags::IN_BATTLE,
                uqm_engine::world::activity::activity_flags::CHECK_ABORT,
            ] {
                world.set_activity(activity | flags);
                for starbase in 0..=1 {
                    world.set_story_state(StoryKey::STARBASE_AVAILABLE, starbase);
                    for bomb in 0..=1 {
                        world.set_story_state(StoryKey::BOMB_CARRIER, bomb);
                        assert_eq!(
                            run_away_allowed(&world),
                            (activity == uqm_engine::world::activity::activity_kinds::IN_ENCOUNTER
                                || activity == uqm_engine::battle::flags::IN_LAST_BATTLE as u16)
                                && starbase != 0
                                && bomb == 0,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn input_mapping_matches_all_byte_patterns() {
        for input in 0u8..=255 {
            let mut expected = 0;
            if input & 1 != 0 {
                expected |= uqm_engine::battle::ai_constants::LEFT as u8;
            } else if input & 2 != 0 {
                expected |= uqm_engine::battle::ai_constants::RIGHT as u8;
            }
            if input & 4 != 0 {
                expected |= uqm_engine::battle::ai_constants::THRUST as u8;
            }
            if input & 8 != 0 {
                expected |= uqm_engine::battle::ai_constants::WEAPON as u8;
            }
            if input & 16 != 0 {
                expected |= uqm_engine::battle::ai_constants::SPECIAL as u8;
            }
            assert_eq!(ship_input(input, 1), expected);
            assert_eq!(ship_input(input, u16::MAX), expected);
            assert_eq!(ship_input(input, 0), 0);
        }
        for speed in 0..=254 {
            assert_eq!(frame_interval(840, speed), Some(35 / (speed as u32 + 1)));
        }
    }

    #[test]
    fn frame_pacing_is_24hz_before_speed_division() {
        assert_eq!(frame_interval(840, 0), Some(35));
        assert_eq!(frame_interval(840, 1), Some(17));
        assert_eq!(frame_interval(840, 3), Some(8));
        assert_eq!(frame_interval(840, 255), None);
        assert_eq!(frame_interval(1000, 2), Some(13));
    }
    #[test]
    fn local_sides_precede_network_sides() {
        assert_eq!(battle_input_order(&[8, 1], 8), [1, 0]);
        assert_eq!(battle_input_order(&[1, 1], 8), [0, 1]);
        assert_eq!(battle_input_order(&[8, 8], 8), [0, 1]);
    }
    #[test]
    fn input_left_wins_and_dead_crew_cannot_act() {
        let both = BATTLE_LEFT | BATTLE_RIGHT | BATTLE_THRUST | BATTLE_WEAPON | BATTLE_SPECIAL;
        assert_eq!(
            ship_input(both, 1),
            (uqm_engine::battle::ai_constants::LEFT
                | uqm_engine::battle::ai_constants::THRUST
                | uqm_engine::battle::ai_constants::WEAPON
                | uqm_engine::battle::ai_constants::SPECIAL) as u8
        );
        assert_eq!(ship_input(both, 0), 0);
    }
}
