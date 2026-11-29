//! Starbase encounters, menus and retained flagship drawing.
use crate::starbase::draw::draw_base_state_strings;
use crate::starbase::draw::rotate_starbase;
use crate::starbase::draw::StarbaseAnimation;
use crate::starbase::graphics::Graphics;
use crate::starbase::platform::StatusMessageMode;
use crate::starbase::starbase_menu::StarbaseState;
use crate::ui::settings::stop_music;
use crate::ui::sis;
use uqm_engine::graphics::colormap::{FADE_ALL_TO_BLACK, FADE_ALL_TO_COLOR};
use uqm_engine::graphics::{context::ContextLease, drawable::LoadedDrawable, geometry::Color};
use uqm_engine::input::{frames::*, InputSession};
use uqm_engine::sound::resource_types::LoadedMusic;
use uqm_engine::time::counter_abi::ONE_SECOND;
use uqm_engine::world::activity::activity_flags;
use uqm_engine::world::activity::ActivityKind;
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
    initialized: bool,
    state: StarbaseState,
    art: Option<LoadedDrawable>,
    music: Option<LoadedMusic>,
    animation: StarbaseAnimation,
}
fn finish_starbase_screen(world: &mut World, menu: &mut StarbaseSession) -> bool {
    menu.art = None;
    stop_music();
    menu.music = None;
    if menu.state == StarbaseState::DepartBase {
        if world.activity() & (activity_flags::CHECK_ABORT | activity_flags::CHECK_LOAD) == 0 {
            world.set_story_state(StoryKey::STARBASE_VISITED, 0);
        }
        return false;
    }
    menu.initialized = false;
    true
}
fn activate_starbase_selection(
    input: &InputSession,
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    menu: &mut StarbaseSession,
    services: &super::MenuServices,
) -> bool {
    if !finish_starbase_screen(cx.world, menu) {
        return false;
    }
    match menu.state {
        StarbaseState::TalkCommander => {
            io.observer.checkpoint(&CheckpointView::StarbaseMenu(false));
            cx.kernel.input_runtime().flush();
            (services.communicate)(
                cx,
                io,
                uqm_engine::species::conv::COMMANDER,
                Default::default(),
            );
            io.observer.checkpoint(&CheckpointView::StarbaseMenu(true));
            cx.world
                .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u8::MAX as u32);
        }
        StarbaseState::OutfitStarship | StarbaseState::Shipyard => {
            input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
            menu.music = if menu.state == StarbaseState::OutfitStarship {
                super::outfit::run(cx, io, services)
            } else {
                super::shipyard::run(cx, io, services)
            };
            menu.initialized = false;
        }
        StarbaseState::DepartBase => unreachable!(),
    }
    true
}
fn update_starbase_screen(
    cx: &mut Cx<'_>,
    input: &InputSession,
    menu: &mut StarbaseSession,
) -> bool {
    if cx.world.activity() & (activity_flags::CHECK_ABORT | activity_flags::CHECK_LOAD) != 0 {
        menu.state = StarbaseState::DepartBase;
        return false;
    }
    input.set_menu_sounds(SOUND_ARROWS, SOUND_SELECT);
    if !menu.initialized {
        cx.world.last_activity &= !activity_flags::CHECK_LOAD;
        sis::clear_flash(cx.kernel);
        if menu.music.is_some() {
            stop_music();
            menu.music = None;
        }
        menu.initialized = true;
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
        draw_base_state_strings(&graphics, None, menu.state);
        screen.transition(input, None);
        crate::ui::settings::play_loaded_music(cx.world, menu.music.as_ref(), 1, 1);
        drop(batch);
    } else if input.pulsed().menu[KEY_MENU_SELECT as usize] != 0 {
        return false;
    } else {
        let mut state = menu.state;
        if input.pulsed().menu[KEY_MENU_LEFT as usize] != 0
            || input.pulsed().menu[KEY_MENU_UP as usize] != 0
        {
            state = state.previous();
        } else if input.pulsed().menu[KEY_MENU_RIGHT as usize] != 0
            || input.pulsed().menu[KEY_MENU_DOWN as usize] != 0
        {
            state = state.next();
        }
        let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
        let batch = screen.batch();
        let graphics = Graphics::new(cx.kernel, cx.screen_dimensions(), &screen);
        if state != menu.state {
            draw_base_state_strings(&graphics, Some(menu.state), state);
            menu.state = state;
        }
        rotate_starbase(&graphics, &mut menu.animation, None, input.now().0);
        drop(batch);
        cx.kernel.input_runtime().sleep(cx, ONE_SECOND / 30);
    }
    true
}

fn do_time_passage(cx: &mut Cx<'_>) {
    let interval = (ONE_SECOND * 2) as i16;
    let deadline = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context)
        .fade_screen(FADE_ALL_TO_BLACK, interval);
    cx.kernel.input_runtime().sleep_until(cx, deadline);
    crate::navigation::events::advance_days(cx, 14);
}

fn cleanup_after_star_base(world: &mut World) {
    if world.activity() & (activity_flags::CHECK_LOAD | activity_flags::CHECK_ABORT) == 0 {
        world.set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 0);
        world.set_activity(activity_flags::CHECK_LOAD);
        world.next_activity =
            (ActivityKind::InInterplanetary as u32) as u16 | activity_flags::START_INTERPLANETARY;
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
        uqm_engine::species::conv::COMMANDER,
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
    if cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) == 2 {
        cx.world.select_star(None);
        cx.world
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u8::MAX as u32);
    }
    if cx.world.story_state(StoryKey::STARBASE_AVAILABLE) == 0 {
        io.observer.checkpoint(&CheckpointView::EncounterDispatch(
            uqm_engine::species::conv::COMMANDER,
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
        (services.communicate)(
            cx,
            io,
            uqm_engine::species::conv::ILWRATH,
            Default::default(),
        );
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
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u8::MAX as u32);
    }
    let previous = cx
        .kernel
        .set_status_message_mode(StatusMessageMode::ResUnits as u32);
    if cx.world.story_state(StoryKey::MOONBASE_ON_SHIP) != 0
        || cx.world.story_state(StoryKey::CHMMR_BOMB_STATE) == 2
    {
        do_time_passage(cx);
        if cx.world.data.flagship.crew_enlisted == u16::MAX {
            return None;
        }
        io.observer.checkpoint(&CheckpointView::EncounterDispatch(
            uqm_engine::species::conv::COMMANDER,
        ));
        talk_to_commander(cx, io, services, (FADE_IN_SCREEN, ONE_SECOND * 2));
        if cx.world.activity() & activity_flags::CHECK_ABORT != 0 {
            return None;
        }
        cx.world
            .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, u8::MAX as u32);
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
        initialized: false,
        state: StarbaseState::TalkCommander,
        art: None,
        music: None,
        animation: StarbaseAnimation::default(),
    };
    io.observer.checkpoint(&CheckpointView::StarbaseMenu(true));
    cx.run_input(io, true, |cx, io| {
        if update_starbase_screen(cx, input, &mut menu) {
            true
        } else {
            activate_starbase_selection(input, cx, io, &mut menu, services)
        }
    });
    io.observer.checkpoint(&CheckpointView::StarbaseMenu(false));
    cx.kernel.set_status_message_mode(previous);
    cleanup_after_star_base(cx.world);
}
/// Advance fourteen days, finish bomb installation and force a SolarSys reload.
pub fn install_bomb_at_earth(cx: &mut Cx<'_>) {
    do_time_passage(cx);
    let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
    screen.transition_source(None);
    screen.set_background(BLACK);
    screen.clear();
    let deadline = screen.fade_screen(FADE_ALL_TO_COLOR, 0);
    cx.kernel.input_runtime().sleep_until(cx, deadline);
    cx.world.set_story_state(StoryKey::CHMMR_BOMB_STATE, 3);
    cx.world.set_activity(activity_flags::CHECK_LOAD);
    cx.world.next_activity =
        (ActivityKind::InInterplanetary as u32) as u16 | activity_flags::START_INTERPLANETARY;
    cx.world.select_star(None);
}
