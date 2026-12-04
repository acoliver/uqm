//! Starbase encounters, menus and retained flagship drawing.
use crate::comm::dispatch::Conversation;
use crate::starbase::draw::draw_base_state_strings;
use crate::starbase::draw::rotate_starbase;
use crate::starbase::draw::StarbaseAnimation;
use crate::starbase::graphics::Graphics;
use crate::starbase::visit::{self, CleanupOutcome, TimePassage, IN_STARBASE_MARK};
use crate::starbase::{MenuCommand, MenuPulses, StarbaseFrameInput, StarbaseMenu, StarbaseStep};
use crate::ui::settings::stop_music;
use crate::ui::sis;
use crate::ui::sis::status::StatusMessageMode;
use uqm_engine::graphics::colormap::{FADE_ALL_TO_BLACK, FADE_ALL_TO_COLOR};
use uqm_engine::graphics::{context::ContextLease, drawable::LoadedDrawable, geometry::Color};
use uqm_engine::input::InputSession;
use uqm_engine::sound::resource_types::LoadedMusic;
use uqm_engine::time::counter_abi::ONE_SECOND;
use uqm_engine::world::activity::activity_flags;
use uqm_engine::world::activity::ActivityValue;
use uqm_engine::{
    battle::Cx,
    observe::{CheckpointView, Io},
    StoryKey, World,
};
const CROSSFADE_SCREEN: u32 = 2;
const FADE_IN_SCREEN: u32 = 3;
const SOUND_ARROWS: u16 = 0x0f;
const SOUND_SELECT: u16 = 1 << 4;
const BLACK: Color = super::rgb15(0, 0, 0);
struct StarbaseSession {
    selection: StarbaseMenu,
    art: Option<LoadedDrawable>,
    music: Option<LoadedMusic>,
    animation: StarbaseAnimation,
}
fn release_starbase_screen(menu: &mut StarbaseSession) {
    menu.art = None;
    stop_music();
    menu.music = None;
}
fn activate_starbase_selection(
    input: &InputSession,
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    menu: &mut StarbaseSession,
    services: &super::MenuServices,
    command: MenuCommand,
) {
    release_starbase_screen(menu);
    match command {
        MenuCommand::Talk => {
            io.observer.checkpoint(&CheckpointView::StarbaseMenu(false));
            cx.kernel.input_runtime().flush();
            (services.communicate)(cx, io, Conversation::Commander, Default::default());
            io.observer.checkpoint(&CheckpointView::StarbaseMenu(true));
            cx.world
                .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u32::from(IN_STARBASE_MARK));
        }
        MenuCommand::Outfit | MenuCommand::Shipyard => {
            input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
            menu.music = if command == MenuCommand::Outfit {
                super::outfit::run(cx, io, services)
            } else {
                super::shipyard::run(cx, io, services)
            };
        }
    }
}
fn initialize_starbase(cx: &mut Cx<'_>, input: &InputSession, menu: &mut StarbaseSession) {
    sis::clear_flash(cx.kernel);
    if menu.music.is_some() {
        stop_music();
        menu.music = None;
    }
    menu.art = LoadedDrawable::load(
        &cx.kernel.renderer,
        &cx.kernel.content(),
        c"graphics.starbase",
    )
    .ok();
    menu.music = LoadedMusic::load(&cx.kernel.content(), c"music.starbase").ok();
    let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
    screen.transition_source(None);
    let batch = screen.batch();
    screen.set_background(BLACK);
    screen.clear();
    let graphics = Graphics::new(cx.kernel, cx.screen_dimensions(), &screen);
    let frame = menu
        .art
        .as_ref()
        .unwrap_or_else(|| panic!("starbase graphics missing"))
        .lease()
        .frame(0)
        .unwrap_or_else(|| panic!("starbase art has no frame"));
    rotate_starbase(
        &graphics,
        &mut menu.animation,
        Some(frame.bits()),
        input.now().0,
    );
    draw_base_state_strings(&graphics, None, menu.selection.state());
    screen.transition(input, None);
    crate::ui::settings::play_loaded_music(cx.world, menu.music.as_ref(), 1, 1);
    drop(batch);
}

fn starbase_frame(
    cx: &mut Cx<'_>,
    input: &InputSession,
    io: &mut Io<'_>,
    menu: &mut StarbaseSession,
    services: &super::MenuServices,
) -> bool {
    let (selection, step) = menu.selection.step(StarbaseFrameInput {
        pulses: MenuPulses::read(input),
        activity: ActivityValue::new(cx.world.activity()),
        last_activity: ActivityValue::new(cx.world.last_activity),
    });
    menu.selection = selection;
    if cx.world.activity() & (activity_flags::CHECK_ABORT | activity_flags::CHECK_LOAD) == 0 {
        input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
    }
    match step {
        StarbaseStep::Initialize { last_activity } => {
            cx.world.last_activity = last_activity.0;
            initialize_starbase(cx, input, menu);
        }
        StarbaseStep::Run(command) => {
            activate_starbase_selection(input, cx, io, menu, services, command)
        }
        StarbaseStep::Depart {
            clear_starbase_visited,
        } => {
            release_starbase_screen(menu);
            if clear_starbase_visited {
                cx.world.set_story_state(StoryKey::STARBASE_VISITED, 0);
            }
            return false;
        }
        step => animate_starbase(cx, input, menu, step),
    }
    true
}

fn animate_starbase(
    cx: &mut Cx<'_>,
    input: &InputSession,
    menu: &mut StarbaseSession,
    step: StarbaseStep,
) {
    let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
    let batch = screen.batch();
    let graphics = Graphics::new(cx.kernel, cx.screen_dimensions(), &screen);
    if let StarbaseStep::Highlight { from, to } = step {
        draw_base_state_strings(&graphics, Some(from), to);
    }
    rotate_starbase(&graphics, &mut menu.animation, None, input.now().0);
    drop(batch);
    cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 30);
}

fn apply_time_passage(cx: &mut Cx<'_>, passage: TimePassage) {
    let interval = (ONE_SECOND * passage.fade_seconds) as i16;
    let deadline = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context)
        .fade_screen(FADE_ALL_TO_BLACK, interval);
    cx.kernel.input_runtime().sleep_until(cx, deadline);
    crate::navigation::events::advance_days(cx, passage.days as i32);
}

fn cleanup_after_star_base(world: &mut World) {
    if let CleanupOutcome::Apply {
        global_flags_and_data,
        current_activity,
        next_activity,
    } = visit::cleanup_after_starbase(ActivityValue::new(world.activity()))
    {
        world.set_story_state(
            StoryKey::GLOBAL_FLAGS_AND_DATA,
            u32::from(global_flags_and_data),
        );
        world.set_activity(current_activity.0);
        world.next_activity = next_activity.0;
    }
}

fn talk_to_commander(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    services: &super::MenuServices,
    intro: (u32, u32),
) {
    (services.communicate)(
        cx,
        io,
        Conversation::Commander,
        crate::comm::CommOptions {
            intro,
            ..Default::default()
        },
    );
}

fn prepare_starbase_visit(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    services: &super::MenuServices,
) -> Option<u32> {
    if cx.world.story_state(StoryKey::CHMMR_BOMB_STATE)
        == u32::from(visit::CHMMR_BOMB_STATE_TRANSPORTED)
    {
        cx.world.select_star(None);
        cx.world
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u32::from(IN_STARBASE_MARK));
    }
    if cx.world.story_state(StoryKey::STARBASE_AVAILABLE) == 0 {
        io.observer.checkpoint(&CheckpointView::EncounterDispatch(
            Conversation::Commander.external_id(),
        ));
        talk_to_commander(cx, io, services, (CROSSFADE_SCREEN, 0));
        if cx.world.story_state(StoryKey::PROBE_ILWRATH_ENCOUNTER) == 0
            || cx.world.activity() & activity_flags::CHECK_ABORT != 0
        {
            cleanup_after_star_base(cx.world);
            return None;
        }
        let ship = crate::comm::dispatch::clone_npc_fragment(
            cx.world,
            uqm_engine::species::ship::ILWRATH_SHIP,
            7,
        )
        .unwrap_or_else(|| panic!("starbase Ilwrath fragment capacity"));
        cx.world.npc_built_ships().get_mut(ship).race_id = u8::MAX;
        (services.communicate)(cx, io, Conversation::Ilwrath, Default::default());
        if cx.world.data.flagship.crew_enlisted == u16::MAX
            || cx.world.activity() & activity_flags::CHECK_ABORT != 0
        {
            return None;
        }
        talk_to_commander(cx, io, services, (CROSSFADE_SCREEN, 0));
        if cx.world.activity() & activity_flags::CHECK_ABORT != 0 {
            return None;
        }
        cx.world
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u32::from(IN_STARBASE_MARK));
    }
    let previous = cx
        .kernel
        .set_status_message_mode(StatusMessageMode::ResUnits as u32);
    if let Some(passage) = visit::entry_time_passage(
        cx.world.story_state(StoryKey::MOONBASE_ON_SHIP) != 0,
        cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) as u8,
    ) {
        apply_time_passage(cx, passage);
        if cx.world.data.flagship.crew_enlisted == u16::MAX {
            return None;
        }
        io.observer.checkpoint(&CheckpointView::EncounterDispatch(
            Conversation::Commander.external_id(),
        ));
        talk_to_commander(
            cx,
            io,
            services,
            (FADE_IN_SCREEN, ONE_SECOND * passage.fade_seconds),
        );
        if cx.world.activity() & activity_flags::CHECK_ABORT != 0 {
            return None;
        }
        cx.world
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u32::from(IN_STARBASE_MARK));
    }
    Some(previous)
}

/// Run the retained visit and its synchronous campaign submodes.
pub fn run_starbase_visit(cx: &mut Cx<'_>, io: &mut Io<'_>, services: &super::MenuServices) {
    let Some(previous) = prepare_starbase_visit(cx, io, services) else {
        return;
    };
    let runtime = cx.kernel.input_runtime();
    let input = runtime.input();
    let mut menu = StarbaseSession {
        selection: StarbaseMenu::new(),
        art: None,
        music: None,
        animation: StarbaseAnimation::default(),
    };
    io.observer.checkpoint(&CheckpointView::StarbaseMenu(true));
    cx.run_input(io, true, |cx, io| {
        starbase_frame(cx, input, io, &mut menu, services)
    });
    io.observer.checkpoint(&CheckpointView::StarbaseMenu(false));
    cx.kernel.set_status_message_mode(previous);
    cleanup_after_star_base(cx.world);
}
/// Advance fourteen days, finish bomb installation and force a SolarSys reload.
pub fn install_bomb_at_earth(cx: &mut Cx<'_>) {
    apply_time_passage(cx, TimePassage::ARRIVAL);
    let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
    screen.transition_source(None);
    screen.set_background(BLACK);
    screen.clear();
    let deadline = screen.fade_screen(FADE_ALL_TO_COLOR, 0);
    cx.kernel.input_runtime().sleep_until(cx, deadline);
    cx.world.set_story_state(StoryKey::CHMMR_BOMB_STATE, 3);
    cx.world.set_activity(activity_flags::CHECK_LOAD);
    cx.world.next_activity = visit::departure_activity().0;
    cx.world.select_star(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{observe::Unobserved, state::game_state::StoryState};

    #[test]
    #[serial_test::serial]
    fn moonbase_arrival_advances_calendar_before_opening_the_commander_dialogue() {
        if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
            module_path!(),
            "::moonbase_arrival_advances_calendar_before_opening_the_commander_dialogue"
        )) {
            return;
        }
        let mut game = crate::test_support::native_game();
        let display =
            uqm_engine::test_support::campaign_display::CampaignDisplay::install(&mut game)
                .unwrap();
        game.kernel.screen_context = game.kernel.status_context;
        let screen = ContextLease::require(&game.kernel.renderer, game.kernel.screen_context);
        screen.set_frame(uqm_engine::graphics::drawable::ContextFrame::retain(
            &game.kernel.renderer,
            game.kernel.screen,
        ));
        game.world.story = Some(StoryState::new());
        game.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 1);
        game.world.set_story_state(StoryKey::MOONBASE_ON_SHIP, 1);
        game.world.clock.init();
        game.world.clock.phase.day_index = 1;
        let services = super::super::MenuServices {
            communicate: |cx, _, conversation, options| {
                assert_eq!(conversation, Conversation::Commander);
                assert_eq!(options.intro, (FADE_IN_SCREEN, ONE_SECOND * 2));
                assert_eq!(cx.world.clock.date().1, 15);
                cx.world
                    .activity_control()
                    .raise_flags(activity_flags::CHECK_ABORT);
                0
            },
            game_options: |_, _| panic!("arrival did not open game options"),
            ship_spin: |_, _, _, _| panic!("arrival did not open a ship spin"),
        };
        game.with_context(|cx| {
            run_starbase_visit(
                cx,
                &mut Io {
                    observer: &mut Unobserved,
                },
                &services,
            )
        });
        assert_eq!(game.world.clock.date().1, 15);
        assert_ne!(game.world.activity() & activity_flags::CHECK_ABORT, 0);
        drop(screen);
        display.finish(game);
    }
}
