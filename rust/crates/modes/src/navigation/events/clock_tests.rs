//! The campaign clock entry points: scheduled events run on their day and
//! the status line is redrawn as days pass.

use super::{add_event, advance_days, game_clock_tick};
use uqm_engine::math::INITIAL_SEED;
use uqm_engine::time::clock_abi::{schedule_event, ScheduleOutcome};
use uqm_engine::{
    battle::{Battle, Cx},
    clock::ARILOU_UMGAH_CHECK,
    Game, StoryKey, World,
};

fn world() -> World {
    let mut world = World::new();
    world.clock.init();
    world.story = Some(uqm_engine::world::story::StoryState::new());
    world.clock.phase.year_index = 2156;
    world.clock.phase.month_index = 2;
    world.clock.phase.day_index = 28;
    world
}

#[test]
fn zero_and_negative_day_passage_reset_ticks_without_drawing_or_dispatch() {
    let mut game = Game::new();
    game.world = world();
    game.world.clock.phase.day_in_ticks = 24;
    game.world.clock.phase.tick_count = 5;
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    for days in [0, -1, i32::MIN] {
        advance_days(&mut cx, days);
        assert_eq!(cx.world.clock.date(), (2, 28, 2156));
        assert_eq!(cx.world.clock.phase.tick_count, 24);
        cx.world.clock.phase.tick_count = 5;
    }
    assert_eq!(cx.world.random.seed(), INITIAL_SEED, "clock RNG");
}

#[test]
#[serial_test::serial]
fn supplied_day_passage_and_tick_dispatch_with_real_status_drawing() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::supplied_day_passage_and_tick_dispatch_with_real_status_drawing"
    )) {
        return;
    }
    let mut game = crate::test_support::native_game();
    let display =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    game.world = world();
    game.world.clock.phase.day_in_ticks = 2;
    game.world.clock.phase.tick_count = 1;
    let mut battle = Battle::new();
    {
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        add_event(&mut cx, 1, 0, 1, 0, ARILOU_UMGAH_CHECK as u8)
            .queued_id()
            .unwrap();
        game_clock_tick(&mut cx);
        assert_eq!(cx.world.clock.date(), (2, 29, 2156));
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
        assert_eq!(cx.world.clock.phase.tick_count, 2);
        game_clock_tick(&mut cx);
        assert_eq!(cx.world.clock.date(), (2, 29, 2156));
        assert_eq!(cx.world.clock.phase.tick_count, 1);
        cx.world.set_story_state(StoryKey::ARILOU_CHECKED_UMGAH, 0);
        add_event(&mut cx, 1, 0, 1, 0, ARILOU_UMGAH_CHECK as u8)
            .queued_id()
            .unwrap();
        advance_days(&mut cx, 2);
        assert_eq!(cx.world.clock.date(), (3, 2, 2156));
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
        assert_eq!(cx.world.clock.phase.tick_count, 2);
        assert_eq!(cx.world.clock.events_ref().count(), 0);
        assert_eq!(cx.world.random.seed(), INITIAL_SEED, "clock RNG");
    }
    let context = uqm_engine::graphics::context::ContextLease::require(
        &game.kernel.renderer,
        game.kernel.status_context,
    );
    context.flush();
    let frame = uqm_engine::graphics::drawable::ContextFrame::retain(
        &game.kernel.renderer,
        game.kernel.screen,
    );
    let pixel = frame.pixel(uqm_engine::graphics::geometry::Point { x: 2, y: 130 });
    assert_eq!((pixel.r, pixel.g, pixel.b), (0, 66, 0));
    display.finish(game);
}

#[test]
fn scheduling_dispatches_immediate_events_even_when_the_pool_is_full() {
    let mut world = world();
    let mut dispatch = super::dispatcher((320, 240));
    assert_eq!(
        schedule_event(&mut world, &mut dispatch, 0, 2, 27, 2156, 99),
        ScheduleOutcome::Past
    );
    assert_eq!(world.clock.events_ref().count(), 0);
    for selector in 0..uqm_engine::clock::NUM_EVENTS {
        assert!(
            schedule_event(&mut world, &mut dispatch, 1, 0, 1, 0, selector as u8)
                .queued_id()
                .is_some()
        );
    }
    assert_eq!(
        schedule_event(&mut world, &mut dispatch, 1, 0, 1, 0, 99),
        ScheduleOutcome::Full
    );
    assert_eq!(
        schedule_event(
            &mut world,
            &mut dispatch,
            1,
            0,
            0,
            0,
            ARILOU_UMGAH_CHECK as u8
        ),
        ScheduleOutcome::Immediate
    );
    assert_eq!(world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
    assert_eq!(
        world.clock.events_ref().count(),
        uqm_engine::clock::NUM_EVENTS
    );
    assert_eq!(
        world.random.seed(),
        uqm_engine::math::INITIAL_SEED,
        "story event sampled RNG"
    );
}

#[test]
#[serial_test::serial]
fn partial_day_rate_change_preserves_dispatch_phase_between_independent_worlds() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::partial_day_rate_change_preserves_dispatch_phase_between_independent_worlds"
    )) {
        return;
    }
    let mut game = Game::new();
    let display =
        uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game).unwrap();
    game.world = world();
    let mut other = world();
    let mut battle = Battle::new();
    for world in [&mut game.world, &mut other] {
        let mut cx = Cx::new(&mut battle, world, &mut game.kernel);
        cx.world.clock.set_rate(2);
        add_event(&mut cx, 1, 0, 1, 0, ARILOU_UMGAH_CHECK as u8)
            .queued_id()
            .unwrap();
        for _ in 0..12 {
            game_clock_tick(&mut cx);
        }
        assert_eq!(cx.world.clock.date(), (2, 28, 2156));
        assert_eq!(cx.world.clock.phase.tick_count, 36);
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
        assert_eq!(cx.world.clock.events_ref().count(), 1);
    }
    {
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        cx.world.clock.set_rate(1);
        assert_eq!(cx.world.clock.phase.day_in_ticks, 24);
        assert_eq!(cx.world.clock.phase.tick_count, 18);
        assert_eq!(cx.world.clock.date(), (2, 28, 2156));
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
        assert_eq!(cx.world.clock.events_ref().count(), 1);
        for _ in 0..17 {
            game_clock_tick(&mut cx);
        }
        assert_eq!(cx.world.clock.phase.tick_count, 1);
        assert_eq!(cx.world.clock.date(), (2, 28, 2156));
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
        assert_eq!(cx.world.clock.events_ref().count(), 1);
        game_clock_tick(&mut cx);
        assert_eq!(cx.world.clock.date(), (2, 29, 2156));
        assert_eq!(cx.world.clock.phase.tick_count, 24);
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
        assert_eq!(cx.world.clock.events_ref().count(), 0);
    }
    assert_eq!(other.clock.phase.day_in_ticks, 48);
    assert_eq!(other.clock.phase.tick_count, 36);
    assert_eq!(other.clock.date(), (2, 28, 2156));
    assert_eq!(other.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
    assert_eq!(other.clock.events_ref().count(), 1);
    {
        let mut cx = Cx::new(&mut battle, &mut other, &mut game.kernel);
        for _ in 0..35 {
            game_clock_tick(&mut cx);
        }
        assert_eq!(cx.world.clock.phase.tick_count, 1);
        assert_eq!(cx.world.clock.date(), (2, 28, 2156));
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 0);
        assert_eq!(cx.world.clock.events_ref().count(), 1);
        game_clock_tick(&mut cx);
        assert_eq!(cx.world.clock.date(), (2, 29, 2156));
        assert_eq!(cx.world.clock.phase.tick_count, 48);
        assert_eq!(cx.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
        assert_eq!(cx.world.clock.events_ref().count(), 0);
    }
    assert_eq!(game.world.clock.date(), (2, 29, 2156));
    assert_eq!(game.world.clock.phase.day_in_ticks, 24);
    assert_eq!(game.world.clock.phase.tick_count, 24);
    assert_eq!(game.world.story_state(StoryKey::ARILOU_CHECKED_UMGAH), 2);
    assert_eq!(game.world.clock.events_ref().count(), 0);
    assert_eq!(game.world.random.seed(), INITIAL_SEED, "clock RNG");
    assert_eq!(other.random.seed(), INITIAL_SEED, "clock RNG");
    drop(other);
    display.finish(game);
}
