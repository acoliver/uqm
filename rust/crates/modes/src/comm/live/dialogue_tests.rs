//! Every race conversation runs through its live host: the intro, a walk
//! through the offered responses, the post-encounter step and teardown.
//! The walks use a phrase table where every phrase has text, so each
//! response the scripts offer can be built and chosen.

use crate::comm::lifecycle::{self, DialogueKind};
use crate::comm::Comm;
use std::cell::{Cell, RefCell};
use uqm_engine::strings::{conversation::ConversationTable, owned_table::LoadedTextTable};
use uqm_engine::{
    battle::{input::InputContext, Battle, Cx},
    input::{Frame, InputRuntime, InputSession},
    observe::{InputView, Io, Observer, Unobserved},
    species::ship::YEHAT_REBEL_SHIP,
    world::story::StoryState,
    Game, StoryKey, World,
};

/// Runs input frames on a synthetic clock. Sleeping until a deadline also
/// lets queued alien speech finish.
struct Pacing(InputSession, Cell<u32>, u32);

thread_local! {
    static PACING_SLEEPS: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
    static RELEASE_LEFT_ON_SLEEP: Cell<bool> = const { Cell::new(false) };
}

fn release_left_on_next_sleep() {
    RELEASE_LEFT_ON_SLEEP.with(|release| release.set(true));
}

fn take_pacing_sleeps() -> Vec<(u32, u32)> {
    PACING_SLEEPS.with(|sleeps| std::mem::take(&mut *sleeps.borrow_mut()))
}

impl InputRuntime for Pacing {
    fn input(&self) -> &InputSession {
        &self.0
    }
    fn now(&self) -> u32 {
        self.1.get()
    }
    fn observer(&self) -> Box<dyn Observer> {
        Box::new(Unobserved)
    }
    fn yield_poll(&self, _: &mut Cx<'_>) {}
    fn yield_task(&self, _: &mut Cx<'_>) {}
    fn sleep(&self, _: &mut Cx<'_>, _: u32) {}
    fn sleep_until(&self, _: &mut Cx<'_>, deadline: u32) {
        PACING_SLEEPS.with(|sleeps| {
            sleeps
                .borrow_mut()
                .push((deadline, uqm_engine::test_support::music_fade_interval()));
        });
        if RELEASE_LEFT_ON_SLEEP.with(Cell::get) {
            RELEASE_LEFT_ON_SLEEP.with(|release| release.set(false));
            let left = uqm_engine::input_port::frames::KEY_MENU_LEFT as usize;
            self.0.set_menu_key(left, false);
            let immediate = self.0.immediate();
            self.0.advance(immediate, immediate, 0);
        }
        uqm_engine::sound::heart_ffi::jump_track();
    }
    fn flush(&self) {}
    fn confirm_exit(&self, _: &mut Cx<'_>) -> bool {
        false
    }
    fn update(&self, _: &mut Cx<'_>) {}
    fn run(&self, cx: &mut Cx<'_>, io: &mut Io<'_>, _reset: bool, frame: &mut dyn Frame) {
        for _ in 0..4096 {
            self.1.set(self.now().wrapping_add(self.2));
            if uqm_engine::host::is_replay() {
                uqm_engine::host::advance_to(uqm_engine::host::now_ticks() + self.2);
            }
            if frame.admit(cx, io, InputView::BeforeUpdate).stop
                || (frame.samples_controls_automatically()
                    && frame
                        .admit(cx, io, InputView::AfterUpdate(cx.world.activity()))
                        .stop)
            {
                return;
            }
            if !cx.present_input_background(self.now(), io) {
                if let Some(hook) = self.0.callback() {
                    hook.call(&mut |view| io.observer.checkpoint(&view), self.0.controls());
                }
            }
            let keep = frame.frame(cx, io);
            io.observer.simulation(cx, "input-loop");
            if !keep {
                return;
            }
        }
        panic!("conversation input loop did not finish");
    }
    fn battle_input(&self, _: &InputContext) -> u8 {
        0
    }
}

const KINDS: [DialogueKind; DialogueKind::ALL.len()] = {
    use DialogueKind::*;
    [
        Blackur, Chmmr, Yehat, Umgah, Mycon, Talkpet, Utwig, Druuge, Syreen, Orz, Spahome, Ilwrath,
        Starbas, Slyhome, Arilou, Supox, Shofixt, Pkunk, Rebel, Slyland, Vux, Melnorm, Zoqfot,
        Comandr, Urquan, Thradd, Spathi,
    ]
};

/// Story fields chosen by `pick(field, width_mask)`. Counters the scripts
/// advance from zero and cap (visits, counts, mineral loads) are held to
/// the range the scripts leave them in, and the starbase visit date is a
/// calendar date.
fn story_with(mut pick: impl FnMut(u32) -> u32) -> Vec<(StoryKey, u32)> {
    let mut chosen: Vec<_> = uqm_engine::world::story::GAME_STATE_FIELDS
        .iter()
        .map(|&(name, start, end)| {
            let width = end - start + 1;
            let counter = name.ends_with("_VISITS") || name.ends_with("_COUNT");
            let mask = if counter {
                1
            } else if name.ends_with("_MINERAL_LOAD") {
                3
            } else if width >= 32 {
                u32::MAX
            } else {
                (1u32 << width) - 1
            };
            let key = StoryKey::from_name(name).unwrap_or_else(|| panic!("{name}"));
            (counter, key, pick(mask) & mask)
        })
        .collect();
    // Some fields alias the bits of others; the counters are written last.
    chosen.sort_by_key(|&(counter, ..)| counter);
    let mut story: Vec<_> = chosen
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .collect();
    let month = story.len() as u32 % 12;
    story.push((StoryKey::STARBASE_MONTH, 1 + month));
    story.push((StoryKey::STARBASE_DAY, 1));
    story
}

/// Story fields drawn from a fixed xorshift seed.
fn drawn_story(seed: u64) -> Vec<(StoryKey, u32)> {
    let mut state = seed;
    story_with(|_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as u32
    })
}

/// Every story field set to 1: each flag-guarded branch taken at once.
fn all_set_story() -> Vec<(StoryKey, u32)> {
    story_with(|_| 1)
}

fn campaign(
    renderer: &uqm_engine::graphics::renderer::Renderer,
    world: &mut World,
    art: uqm_engine::graphics::drawable::FrameId,
    story: &[(StoryKey, u32)],
) {
    use uqm_engine::battle::{frames::FrameSelection, link_queue::ShipPickerResources};
    *world = World::new();
    world.story = Some(StoryState::new());
    world.clock.init();
    for species in 0..=u32::from(YEHAT_REBEL_SHIP) {
        let mut fleets = world.avail_races();
        let id = fleets.alloc().unwrap_or_else(|| panic!("fleet pool"));
        fleets.get_mut(id).actual_strength = 100;
        fleets.get_mut(id).species_id = species;
        fleets.put(id);
        world.retain_fleet_resources(
            species,
            ShipPickerResources::new(None, FrameSelection::retain(renderer, art)),
        );
    }
    let sis = &mut world.data.flagship;
    sis.crew_enlisted = 40;
    sis.fuel_on_board = 5000;
    sis.res_units = 2000;
    sis.num_landers = 2;
    sis.element_amounts = [40; 8];
    sis.total_element_mass = 320;
    // The Starbase conversation is only reached once the starbase has a visit date.
    world.set_story_state(StoryKey::STARBASE_MONTH, 2);
    world.set_story_state(StoryKey::STARBASE_DAY, 17);
    for &(key, value) in story {
        world.set_story_state(key, value);
    }
}

fn phrases() -> ConversationTable {
    ConversationTable::from(LoadedTextTable::fixture(vec![b"Phrase\0".to_vec(); 512]))
}

/// Hail `kind` with the fixture's art and an all-text phrase table, run
/// `body` on the open conversation, then close it. The Starbase and
/// Commander conversations run inside the starbase visit, which shows
/// resource units on the status line.
fn converse<R>(
    cx: &mut Cx<'_>,
    kind: DialogueKind,
    body: impl FnOnce(&mut Comm, &mut Cx<'_>) -> R,
) -> R {
    let status = if matches!(kind, DialogueKind::Starbas | DialogueKind::Comandr) {
        crate::ui::sis::status::StatusMessageMode::ResUnits
    } else {
        crate::ui::sis::status::StatusMessageMode::Credits
    };
    let previous = cx.kernel.set_status_message_mode(status as u32);
    let mut comm = Comm::new();
    let mut descriptor = lifecycle::session(&mut comm, cx, kind);
    descriptor.definition.alien_frame_res = Some(c"fixture.comm.graphics");
    descriptor.definition.alien_font_res = Some(c"fixture.comm.font");
    descriptor.definition.alien_colormap_res = None;
    descriptor.definition.alien_song_res = None;
    descriptor.definition.alien_alt_song_res = None;
    descriptor.definition.conversation_phrases_res = None;
    comm.install_descriptor(descriptor);
    crate::comm::hail::prepare(&mut comm, cx.world, cx.kernel, (320, 240))
        .unwrap_or_else(|error| panic!("{kind:?}: {error}"));
    drop(
        comm.display
            .assets
            .as_mut()
            .map(|assets| assets.intro_batch.take()),
    );
    comm.set_conversation_phrases(Some(phrases()));
    let result = body(&mut comm, cx);
    crate::comm::hail::finish(&mut comm, cx);
    cx.kernel.set_status_message_mode(previous);
    result
}

/// Run one conversation, choosing `choose(step, offered)` at each step.
fn walk(cx: &mut Cx<'_>, kind: DialogueKind, choose: fn(usize, usize) -> usize) -> usize {
    converse(cx, kind, |comm, cx| {
        assert!(crate::comm::hail::start_dialogue(comm, cx));
        let mut delivered = 0;
        for step in 0..24 {
            let offered = comm.responses().count();
            if offered == 0 || crate::comm::talk_segue::check_abort_external(cx.world) {
                break;
            }
            assert!(comm.responses_mut().select(choose(step, offered) as i32));
            let activity = cx.world.activity();
            let choice = crate::comm::talk_segue::select_response(activity, comm)
                .unwrap_or_else(|| panic!("{kind:?} offered a response without a handler"));
            choice.dispatch(
                comm,
                cx,
                &mut Io {
                    observer: &mut Unobserved,
                },
            );
            delivered += 1;
        }
        delivered
    })
}

const POLICIES: [fn(usize, usize) -> usize; 4] = [
    |_, _| 0,
    |_, offered| offered - 1,
    |step, offered| step % offered,
    |step, offered| (step * 7 + 3) % offered,
];

/// Run `body` once per campaign on the display fixture with the conversation
/// resources installed: fixture art, fonts, panels and a pacing runtime.
fn with_fixture(body: impl FnMut(&mut Game, uqm_engine::graphics::drawable::FrameId)) {
    with_frame_ticks(30, body);
}

fn with_frame_ticks(
    ticks: u32,
    mut body: impl FnMut(&mut Game, uqm_engine::graphics::drawable::FrameId),
) {
    use uqm_engine::graphics::{context::ContextLease, drawable::ContextFrame, font::FontLease};
    let mut game = Game::new();
    let display = uqm_engine::test_support::campaign_display::CampaignDisplay::install_prepared(
        &mut game,
        |_| {},
        |game| {
            let space = ContextLease::require(&game.kernel.renderer, game.kernel.status_context);
            space.set_frame(ContextFrame::retain(
                &game.kernel.renderer,
                game.kernel.screen,
            ));
            game.kernel.space_context = Some(space.context());
            game.kernel.radar_context = Some(space.context());
            space.set_font(&FontLease::retain(
                &game.kernel.renderer,
                game.kernel
                    .tiny_font
                    .unwrap_or_else(|| panic!("tiny font fixture")),
            ));
            // Cargo and status panels the starbase and trader scripts redraw,
            // and the slider and oscilloscope frames the talk segue draws.
            let icons = uqm_engine::graphics::drawable::LoadedDrawable::create(
                &game.kernel.renderer,
                8,
                8,
                8,
                128,
            )
            .unwrap_or_else(|| panic!("icon fixture allocation failed"));
            let first = icons
                .lease()
                .frame(0)
                .unwrap_or_else(|| panic!("icon fixture has no frame"));
            game.kernel.misc_data_frame = first;
            game.kernel.flag_stat_frame = first;
            game.kernel.font_grad_frame = first;
            game.kernel.activity_frame = first;
            game.kernel.star_con_font = game.kernel.tiny_font;
            let input = InputSession::new(Default::default(), game.kernel.configuration.clone());
            game.kernel.install_input_runtime(std::rc::Rc::new(Pacing(
                input,
                Default::default(),
                ticks,
            )));
            body(game, first);
            game.kernel.misc_data_frame = uqm_engine::graphics::drawable::FrameId::NULL;
            game.kernel.flag_stat_frame = uqm_engine::graphics::drawable::FrameId::NULL;
            game.kernel.font_grad_frame = uqm_engine::graphics::drawable::FrameId::NULL;
            game.kernel.activity_frame = uqm_engine::graphics::drawable::FrameId::NULL;
            drop(icons);
        },
    )
    .unwrap_or_else(|error| panic!("display fixture: {error}"));
    display.finish(game);
}

fn run_all(story: &[(StoryKey, u32)]) {
    with_fixture(|game, art| {
        for kind in KINDS {
            for policy in POLICIES {
                campaign(&game.kernel.renderer, &mut game.world, art, story);
                let mut battle = Battle::new();
                let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
                walk(&mut cx, kind, policy);
                cx.world.clock.uninit();
            }
        }
    });
}

#[test]
#[serial_test::serial]
fn every_conversation_walks_its_responses_on_a_fresh_campaign() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::every_conversation_walks_its_responses_on_a_fresh_campaign"
    )) {
        return;
    }
    run_all(&[]);
}

#[test]
#[serial_test::serial]
fn every_conversation_walks_its_responses_in_drawn_story_states() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::every_conversation_walks_its_responses_in_drawn_story_states"
    )) {
        return;
    }
    for seed in [
        0x9e37_79b9_7f4a_7c15,
        0x0123_4567_89ab_cdef,
        0x5bd1_e995_c2b2_ae35,
    ] {
        run_all(&drawn_story(seed));
    }
}

/// Authored response handlers used by the fixture corpus.
fn handler_tables() -> Vec<(DialogueKind, Vec<lifecycle::Handler>)> {
    vec![
        {
            use crate::comm::races::arilou::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::ArilouHome,
                H::AngryHomeArilou,
                H::AngrySpaceArilou,
                H::FriendlySpaceArilou,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Arilou, callbacks)
        },
        {
            use crate::comm::races::blackur::Handler as H;
            let callbacks: Vec<_> = [H::Combat, H::Story]
                .into_iter()
                .map(lifecycle::Handler::from)
                .collect();
            (DialogueKind::Blackur, callbacks)
        },
        {
            use crate::comm::races::chmmr::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::NotReady,
                H::ImproveBomb,
                H::ChmmrFree,
                H::ChmmrAdvice,
                H::ChmmrShielded,
                H::AfterBomb,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Chmmr, callbacks)
        },
        {
            use crate::comm::races::druuge::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::Buy,
                H::Trade,
                H::Sell,
                H::ExplainSlaveTrade,
                H::TradeWorld,
                H::BombAmbush,
                H::Space,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Druuge, callbacks)
        },
        {
            use crate::comm::races::melnorm::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::DoRescue,
                H::DoBuy,
                H::DoSell,
                H::NatureOfConversation,
                H::DoBluster,
                H::DoFirstMeeting,
                H::DoMelnormeMiffed,
                H::DoMelnormePissed,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Melnorm, callbacks)
        },
        {
            use crate::comm::races::mycon::Handler as H;
            let callbacks: Vec<_> = [
                H::CombatIsInevitable,
                H::SunDevice,
                H::TrickMycon,
                H::NormalMycon,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Mycon, callbacks)
        },
        {
            use crate::comm::races::orz::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::TaaloWorld,
                H::OrzAllied,
                H::OfferAlliance,
                H::OrzNeutral,
                H::OrzAngry,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Orz, callbacks)
        },
        {
            use crate::comm::races::pkunk::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::PkunkAngry,
                H::DiscussConquer,
                H::OfferAlliance,
                H::AboutPkunk,
                H::AboutIlwrath,
                H::PkunkHome,
                H::PkunkFriendlySpace,
                H::PkunkNeutralSpace,
                H::PkunkMigrate,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Pkunk, callbacks)
        },
        {
            use crate::comm::races::rebel::Handler as H;
            let callbacks: Vec<_> = [H::Exit, H::Info, H::Rebels]
                .into_iter()
                .map(lifecycle::Handler::from)
                .collect();
            (DialogueKind::Rebel, callbacks)
        },
        {
            use crate::comm::races::shofixt::Handler as H;
            let callbacks: Vec<_> = [
                H::Exit,
                H::GiveMaidens,
                H::Console,
                H::Explain,
                H::Realize,
                H::Friendly,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Shofixt, callbacks)
        },
        {
            use crate::comm::races::slyhome::Handler as H;
            let callbacks: Vec<_> = [
                H::Exit,
                H::Home,
                H::Human,
                H::Alien,
                H::Probe,
                H::Function,
                H::Bug,
                H::Fix,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Slyhome, callbacks)
        },
        {
            use crate::comm::races::spahome::Handler as H;
            let callbacks: Vec<_> = [
                H::Exit,
                H::Password,
                H::Council,
                H::Angry,
                H::Alliance,
                H::Learn,
                H::Quest,
                H::Party,
                H::Allies,
                H::Info,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Spahome, callbacks)
        },
        {
            use crate::comm::races::supox::Handler as H;
            let callbacks: Vec<_> = [
                H::AlliedHome,
                H::ExitConversation,
                H::BeforeKohrAh,
                H::AfterKohrAh,
                H::NeutralSupox,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Supox, callbacks)
        },
        {
            use crate::comm::races::syreen::Handler as H;
            let callbacks: Vec<_> = [
                H::FriendlyExit,
                H::Sex,
                H::Foreplay,
                H::AfterAmbush,
                H::AmbushReady,
                H::SyreenShuttle,
                H::NormalSyreen,
                H::InitialSyreen,
                H::SyreenVault,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Syreen, callbacks)
        },
        {
            use crate::comm::races::talkpet::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::MindFuckUrquan,
                H::MindControl,
                H::PetInfo,
                H::PetDevice,
                H::CompelPlayer,
                H::KillPet,
                H::PetDeal,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Talkpet, callbacks)
        },
        {
            use crate::comm::races::thradd::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::ThraddAllies,
                H::ThraddDemeanor,
                H::ThraddCulture,
                H::HelixWorld,
                H::ThraddHostile,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Thradd, callbacks)
        },
        {
            use crate::comm::races::umgah::Handler as H;
            let callbacks: Vec<_> = [
                H::CombatIsInevitable,
                H::Zombies,
                H::NormalUmgah,
                H::UmgahReward,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Umgah, callbacks)
        },
        {
            use crate::comm::races::utwig::Handler as H;
            let callbacks: Vec<_> = [
                H::AlliedHome,
                H::ExitConversation,
                H::BeforeKohrAh,
                H::AfterKohrAh,
                H::NeutralUtwig,
                H::BombWorld,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Utwig, callbacks)
        },
        {
            use crate::comm::races::zoqfot::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::ZoqFotIntro,
                H::FormAlliance,
                H::AquaintZoqFot,
                H::ZoqFotInfo,
                H::ZoqFotHome,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Zoqfot, callbacks)
        },
        {
            use crate::comm::races::ilwrath::Handler as H;
            let callbacks: Vec<_> = [
                H::CombatIsInevitable,
                H::IlwrathGods,
                H::IlwrathInfo,
                H::IlwrathHome,
                H::GodsOrder,
                H::GodsSpeak,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Ilwrath, callbacks)
        },
        {
            use crate::comm::races::spathi::Handler as H;
            let callbacks: Vec<_> = [
                H::ExitConversation,
                H::SpathiOnPluto,
                H::SpathiMustGrovel,
                H::SpathiAllies,
                H::SpathiFriendly,
                H::SpathiBefriend,
                H::SpathiAntagonize,
                H::SpathiNeutral,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Spathi, callbacks)
        },
        {
            use crate::comm::races::starbas::Handler as H;
            let callbacks: Vec<_> = [
                H::ByeBye,
                H::AllianceInfo,
                H::HierarchyInfo,
                H::AlienRaces,
                H::WarInfo,
                H::AncientHistory,
                H::TellHistory,
                H::DefeatUrquan,
                H::TellMission,
                H::TellStarBase,
                H::NeedInfo,
                H::NormalStarbase,
                H::SellMinerals,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Starbas, callbacks)
        },
        {
            use crate::comm::races::urquan::Handler as H;
            let callbacks: Vec<_> = [
                H::Combat,
                H::Normal,
                H::Hypno,
                H::MentionCompulsion,
                H::DescribePet,
                H::DescribeCompulsion,
                H::Loser,
            ]
            .into_iter()
            .map(lifecycle::Handler::from)
            .collect();
            (DialogueKind::Urquan, callbacks)
        },
        {
            use crate::comm::races::vux::Handler as H;
            let callbacks: Vec<_> = [H::Combat, H::Menagerie, H::Normal]
                .into_iter()
                .map(lifecycle::Handler::from)
                .collect();
            (DialogueKind::Vux, callbacks)
        },
        {
            use crate::comm::races::yehat::Handler as H;
            let callbacks: Vec<_> = [H::Exit, H::Royalists, H::StartRevolt, H::Home, H::Space]
                .into_iter()
                .map(lifecycle::Handler::from)
                .collect();
            (DialogueKind::Yehat, callbacks)
        },
    ]
}

#[test]
#[serial_test::serial]
fn authored_handlers_dispatch_into_their_scripts() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::authored_handlers_dispatch_into_their_scripts"
    )) {
        return;
    }
    let stories = [
        Vec::new(),
        all_set_story(),
        drawn_story(0x2545_f491_4f6c_dd1d),
        drawn_story(0x9e37_79b9_7f4a_7c15),
    ];
    with_fixture(|game, art| {
        for (kind, handlers) in handler_tables() {
            for handler in handlers {
                for story in &stories {
                    for reference in [0, 1, 2, 3] {
                        campaign(&game.kernel.renderer, &mut game.world, art, story);
                        let mut battle = Battle::new();
                        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
                        converse(&mut cx, kind, |comm, cx| {
                            handler.dispatch(
                                comm,
                                cx,
                                &mut Io {
                                    observer: &mut Unobserved,
                                },
                                reference,
                            )
                        });
                        cx.world.clock.uninit();
                    }
                }
            }
        }
    });
}

/// Host queries and effects the scripts reach only in narrow story states,
/// each checked against the campaign owner it reads or changes.
#[test]
#[serial_test::serial]
fn host_queries_and_effects_read_and_change_the_supplied_campaign() {
    use crate::comm::host::Host;
    use crate::comm::races::{
        blackur::api::BlackurApi, chmmr::api::ChmmrApi, druuge::api::DruugeApi,
        melnorm::api::MelnormApi, orz::api::OrzApi, pkunk::api::PkunkApi, script::DialogueHost,
        slyland::api::SlylandApi, spahome::api::SpahomeApi, starbas::api::StarbaseApi,
        syreen::api::SyreenApi, talkpet::api::TalkpetApi, umgah::api::UmgahApi,
        urquan::api::UrquanApi, zoqfot::api::ZoqApi,
    };
    use uqm_engine::species::ship::{ORZ_SHIP, PKUNK_SHIP, SPATHI_SHIP};
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::host_queries_and_effects_read_and_change_the_supplied_campaign"
    )) {
        return;
    }
    fn host<H, R>(
        cx: &mut Cx<'_>,
        kind: DialogueKind,
        body: impl FnOnce(&mut Host<'_, '_, H>) -> R,
    ) -> R {
        converse(cx, kind, |comm, cx| body(&mut Host::new(comm, cx)))
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        game.world.clock.phase.year_index = 2157;
        game.world.clock.phase.month_index = 4;
        game.world.clock.phase.day_index = 9;
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);

        let gifted = host(&mut cx, DialogueKind::Pkunk, |h: &mut Host<'_, '_, _>| {
            assert_eq!(PkunkApi::date(h), (2157, 4, 9));
            h.gift_ships()
        });
        assert_eq!(gifted, 4);
        let pkunk = |cx: &Cx<'_>| {
            cx.world
                .built_ships_ref()
                .find(|ship| ship.species_id == u32::from(PKUNK_SHIP))
                .is_some()
        };
        assert!(pkunk(&cx));

        uqm_engine::world::fleet::add_escort_ships(cx.world, ORZ_SHIP as u16, 2);
        host(&mut cx, DialogueKind::Orz, |h: &mut Host<'_, '_, _>| {
            h.remove_escorts(ORZ_SHIP as u16)
        });
        assert!(cx
            .world
            .built_ships_ref()
            .find(|ship| ship.species_id == u32::from(ORZ_SHIP))
            .is_none());

        assert!(!host(
            &mut cx,
            DialogueKind::Spahome,
            |h: &mut Host<'_, '_, _>| h.have_spathi_escort()
        ));
        uqm_engine::world::fleet::add_escort_ships(cx.world, SPATHI_SHIP as u16, 1);
        assert!(host(
            &mut cx,
            DialogueKind::Spahome,
            |h: &mut Host<'_, '_, _>| h.have_spathi_escort()
        ));
        let worth = host(&mut cx, DialogueKind::Starbas, |h: &mut Host<'_, '_, _>| {
            h.escorts_worth()
        });
        assert!(worth > 0);

        cx.world.data.flagship.log_x = 4000;
        cx.world.data.flagship.log_y = 8000;
        let position = host(&mut cx, DialogueKind::Slyland, |h: &mut Host<'_, '_, _>| {
            h.splice(1);
            h.number(42, false);
            h.number(7, true);
            h.position()
        });
        assert_eq!(position.0, 4000);
        assert_eq!(position.1, 8000);

        cx.world.data.game.battle_group_ref = 77;
        cx.world
            .set_story_state(StoryKey::URQUAN_PROBE_GRPOFFS0, 77);
        let (urquan, black) = host(&mut cx, DialogueKind::Urquan, |h: &mut Host<'_, '_, _>| {
            (
                h.group_battle(StoryKey::URQUAN_PROBE_GRPOFFS0),
                h.get(StoryKey::URQUAN_PROBE_GRPOFFS0),
            )
        });
        assert!(urquan);
        assert_eq!(black, 77);
        let group = host(&mut cx, DialogueKind::Blackur, |h: &mut Host<'_, '_, _>| {
            h.battle_group(StoryKey::URQUAN_PROBE_GRPOFFS0)
        });
        assert_eq!(group, (77, 77));

        uqm_engine::world::fleet::add_escort_ships(cx.world, ORZ_SHIP as u16, 12);
        assert_eq!(
            host(&mut cx, DialogueKind::Pkunk, |h: &mut Host<'_, '_, _>| h
                .gift_ships()),
            0,
            "a full hangar takes no gift"
        );
        cx.world.built_ships().reinit();
        cx.world.avail_races().reinit();
        assert_eq!(
            host(&mut cx, DialogueKind::Pkunk, |h: &mut Host<'_, '_, _>| h
                .gift_ships()),
            0,
            "no Pkunk fleet, no gift"
        );
        cx.world.clock.uninit();
        campaign(&cx.kernel.renderer, cx.world, art, &[]);
        cx.world.clock.phase.year_index = 2157;
        cx.world.clock.phase.month_index = 4;

        let biomass = cx.world.data.flagship.total_bio_mass;
        host(&mut cx, DialogueKind::Umgah, |h: &mut Host<'_, '_, _>| {
            h.add_biomass(5)
        });
        assert_eq!(cx.world.data.flagship.total_bio_mass, biomass + 5);

        let (cost, set) = host(&mut cx, DialogueKind::Druuge, |h: &mut Host<'_, '_, _>| {
            let cost = h.crew_cost();
            h.set_crew_cost(cost + 3);
            (cost, h.crew_cost())
        });
        assert_eq!(set, cost + 3);

        let landers = cx.world.data.flagship.num_landers;
        let speech = host(&mut cx, DialogueKind::Syreen, |h: &mut Host<'_, '_, _>| {
            h.add_lander();
            SyreenApi::using_speech(h)
        });
        assert_eq!(cx.world.data.flagship.num_landers, landers + 1);
        assert_eq!(speech, cx.kernel.configuration.preferences().speech != 0);

        cx.world.data.game.glob_flags = 0x80;
        assert_eq!(
            host(&mut cx, DialogueKind::Talkpet, |h: &mut Host<'_, '_, _>| h
                .flags()),
            0x80
        );
        assert_eq!(
            host(&mut cx, DialogueKind::Zoqfot, |h: &mut Host<'_, '_, _>| {
                ZoqApi::date(h)
            }),
            (2157, 4)
        );

        host(&mut cx, DialogueKind::Melnorm, |h: &mut Host<'_, '_, _>| {
            let mut ship = MelnormApi::ship(h);
            ship.fuel_on_board = 1234;
            h.set_ship(ship);
            h.draw_cargo(0, 1);
            h.clear_display();
            let before = h.now();
            h.sleep(1);
            assert!(h.now() >= before);
            assert!(!h.skip_sale());
        });
        assert_eq!(cx.world.data.flagship.fuel_on_board, 1234);

        cx.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 1);
        host(&mut cx, DialogueKind::Chmmr, |h: &mut Host<'_, '_, _>| {
            h.palette(0);
            h.fade_palette(0, 0);
            h.refit()
        });
        assert_eq!(cx.world.data.flagship.res_units, 1_000_000);
        cx.world.clock.uninit();
    });
}

/// Zoq and Pik take turns: the speaker of each line is chosen when the
/// track player reaches that line (its tag callback), not when it is queued.
#[test]
fn zoq_and_pik_speaker_switches_when_its_line_starts() {
    use crate::comm::races::zoqfot::api::Speaker;
    let mut comm = Comm::new();
    comm.race_scratch.last_alien = 1;
    let pik = comm
        .queue_phrase_callback(Some(super::zoqfot::speaker_callback(Speaker::Pik)))
        .unwrap_or_else(|| panic!("Pik line has a tag callback"));
    let zoq = comm
        .queue_phrase_callback(Some(super::zoqfot::speaker_callback(Speaker::Zoq)))
        .unwrap_or_else(|| panic!("Zoq line has a tag callback"));
    comm.apply_phrase_events();
    assert_eq!(
        comm.race_scratch.last_alien, 1,
        "queued lines do not switch yet"
    );
    pik(0);
    comm.apply_phrase_events();
    assert_eq!(comm.race_scratch.last_alien, 2);
    assert_eq!(comm.data.definition.alien_text_baseline.x, 181);
    zoq(0);
    comm.apply_phrase_events();
    assert_eq!(comm.race_scratch.last_alien, 0);
    assert_eq!(comm.data.definition.alien_text_baseline.x, 61);
}

/// The first talk segue of an encounter shows the conversation (alien frame,
/// palette, music at background volume, animations) once, consumes only the
/// kernel's load flag, and is skipped while the campaign is aborting.
#[test]
#[serial_test::serial]
fn first_talk_segue_presents_once_and_consumes_only_the_load_flag() {
    use crate::comm::ffi::{rust_alien_talk_segue, rust_do_communication};
    use crate::comm::talk_segue::WAIT_TRACK_ALL;
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::first_talk_segue_presents_once_and_consumes_only_the_load_flag"
    )) {
        return;
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            let input = InputSession::default();
            let mut observer = uqm_engine::observe::Unobserved;
            let mut io = uqm_engine::observe::Io {
                observer: &mut observer,
            };
            cx.world.last_activity = 0x5003;
            cx.world.set_activity(0x4003);
            assert_eq!(
                rust_alien_talk_segue(comm, &input, cx, &mut io, WAIT_TRACK_ALL),
                0
            );
            assert_eq!(
                cx.world.last_activity, 0x5003,
                "an aborting segue changes nothing"
            );
            assert!(!comm.first_talk_call);

            cx.world.set_activity(3);
            assert_eq!(
                rust_alien_talk_segue(comm, &input, cx, &mut io, WAIT_TRACK_ALL),
                1
            );
            assert_eq!(
                cx.world.last_activity, 0x4003,
                "the first segue consumes CHECK_LOAD"
            );
            assert!(comm.first_talk_call);
            assert!(
                comm.is_talking_finished(),
                "with no track the segue ends at once"
            );

            comm.set_talking_finished(false);
            cx.world.last_activity |= 0x1000;
            rust_alien_talk_segue(comm, &input, cx, &mut io, WAIT_TRACK_ALL);
            assert_eq!(
                cx.world.last_activity, 0x5003,
                "later segues leave the flag alone"
            );
        });
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            let input = InputSession::default();
            let mut observer = uqm_engine::observe::Unobserved;
            let mut io = uqm_engine::observe::Io {
                observer: &mut observer,
            };
            assert!(!comm.is_talking_finished());
            assert_eq!(
                rust_do_communication(comm, &input, cx, &mut io),
                1,
                "the frame that plays the speech keeps the conversation going"
            );
            assert!(comm.is_talking_finished());
            assert!(
                comm.top_response.is_none(),
                "responses are not offered while talking"
            );
        });
        cx.world.clock.uninit();
    });
}

/// Every pixel of the frame the conversation draws into.
fn screen(
    space: &uqm_engine::graphics::context::ContextLease,
) -> Vec<uqm_engine::graphics::geometry::Color> {
    use uqm_engine::graphics::geometry::Point;
    space.flush();
    let frame = space.target();
    let extent = frame.rect().extent;
    (0..extent.height)
        .flat_map(|y| (0..extent.width).map(move |x| Point { x, y }))
        .map(|point| frame.pixel(point))
        .collect()
}

/// The frame showing `statement` under "(In response to your statement)",
/// and the frame with no statement, drawn by the production renderer.
fn statement_frames(
    comm: &Comm,
    space: &uqm_engine::graphics::context::ContextLease,
    activity: u16,
    statement: &[u8],
) -> (
    Vec<uqm_engine::graphics::geometry::Color>,
    Vec<uqm_engine::graphics::geometry::Color>,
) {
    crate::comm::sis_graphics::feedback_player_phrase(comm, activity, Some(statement));
    let shown = screen(space);
    crate::comm::sis_graphics::feedback_player_phrase(comm, activity, None);
    let blank = screen(space);
    assert_ne!(shown, blank, "the statement fixture draws visible text");
    (shown, blank)
}

/// Offer refs 58, 60 and 61, choose 61, and highlight index 1 (ref 69) of the
/// list its callback offers, as the Commander replay fixture does.
fn choose_then_highlight_another(comm: &mut Comm, cx: &mut Cx<'_>) {
    fn offer_next(comm: &mut Comm, _: &mut Cx<'_>, reference: u16) {
        assert_eq!(reference, 61);
        comm.add_response(70, "A A A", None);
        comm.add_response(69, "A A", None);
    }
    comm.add_response(58, "A A A A", None);
    comm.add_response(60, "A A A", None);
    comm.add_response(61, "A", Some(offer_next));
    comm.responses_mut().start_display();
    assert!(comm.responses_mut().select(2));
    let activity = cx.world.activity();
    let choice = crate::comm::talk_segue::select_response(activity, comm)
        .unwrap_or_else(|| panic!("the chosen response has a handler"));
    choice.dispatch(
        comm,
        cx,
        &mut Io {
            observer: &mut Unobserved,
        },
    );
    assert!(comm.responses_mut().select(1));
    crate::comm::sis_graphics::refresh_responses(comm, activity, 0, 2, 1);
}

/// C copies the chosen response into `phrase_buf` (comm.c:943) and replay
/// shows it under "(In response to your statement)" (comm.c:980).
#[test]
#[serial_test::serial]
fn replay_shows_the_statement_the_player_chose() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::replay_shows_the_statement_the_player_chose"
    )) {
        return;
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Comandr, |comm, cx| {
            let space = uqm_engine::graphics::context::ContextLease::require(
                &cx.kernel.renderer,
                cx.kernel.space_context,
            );
            choose_then_highlight_another(comm, cx);
            crate::comm::talk_segue::c_bridge::call_feedback_player_phrase(comm, cx);
            let replayed = screen(&space);
            let (chosen, blank) = statement_frames(comm, &space, cx.world.activity(), b"A");
            assert_ne!(replayed, blank, "replay drew no statement");
            assert_eq!(replayed, chosen, "replay shows the chosen statement");
        });
        cx.world.clock.uninit();
    });
}

/// The summary also shows `phrase_buf` (comm.c:965), not the entry highlighted
/// in the list the choice produced.
#[test]
#[serial_test::serial]
fn summary_shows_the_statement_the_player_chose_not_the_highlighted_entry() {
    use uqm_engine::observe::{CheckpointView, Injected, Presented};
    struct FirstSummaryFrame {
        space: uqm_engine::graphics::context::ContextLease,
        shown: Option<Vec<uqm_engine::graphics::geometry::Color>>,
    }
    impl Observer for FirstSummaryFrame {
        fn input_admitted(&mut self, _: &InputView, _: &mut Cx<'_>) -> Injected {
            Injected::default()
        }
        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            if matches!(view, CheckpointView::CommunicationSummary(false)) && self.shown.is_none() {
                self.shown = Some(screen(&self.space));
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::summary_shows_the_statement_the_player_chose_not_the_highlighted_entry"
    )) {
        return;
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Comandr, |comm, cx| {
            let space = uqm_engine::graphics::context::ContextLease::require(
                &cx.kernel.renderer,
                cx.kernel.space_context,
            );
            choose_then_highlight_another(comm, cx);
            let runtime = cx.kernel.input_runtime();
            let input = runtime.input().clone();
            let cancel = uqm_engine::input_port::frames::KEY_MENU_CANCEL as usize;
            input.set_menu_key(cancel, true);
            input.advance(input.immediate(), input.immediate(), 0);
            let mut observer = FirstSummaryFrame {
                space: space.clone(),
                shown: None,
            };
            crate::comm::sis_graphics::select_conversation_summary(
                comm,
                cx,
                &mut Io {
                    observer: &mut observer,
                },
            );
            input.set_menu_key(cancel, false);
            input.advance(input.immediate(), input.immediate(), 0);
            let summarized = observer
                .shown
                .unwrap_or_else(|| panic!("the summary published its first frame"));
            let activity = cx.world.activity();
            let (highlighted, _) = statement_frames(comm, &space, activity, b"A A");
            let (chosen, _) = statement_frames(comm, &space, activity, b"A");
            assert_ne!(
                summarized, highlighted,
                "summary shows the highlighted entry"
            );
            assert_eq!(summarized, chosen, "summary shows the chosen statement");
        });
        cx.world.clock.uninit();
    });
}

/// One conversation through the frame loop `hail_alien` runs: the first
/// speech, the offered list, a choice whose callback offers the next list,
/// the next speech and an abort, with the observer boundaries in order.
#[test]
#[serial_test::serial]
fn a_conversation_runs_speech_choice_callback_and_speech_through_its_frame_loop() {
    use uqm_engine::observe::{CheckpointView, Injected, Presented};
    #[derive(Debug, PartialEq)]
    enum Seen {
        Offered(usize),
        Ready(bool),
    }
    /// Presses Select on the first offered list and aborts on the next one.
    struct Player {
        seen: Vec<Seen>,
        ready: bool,
        chosen: bool,
    }
    impl Observer for Player {
        fn input_admitted(&mut self, view: &InputView, cx: &mut Cx<'_>) -> Injected {
            if !matches!(view, InputView::BeforeUpdate) {
                return Injected::default();
            }
            let runtime = cx.kernel.input_runtime();
            let input = runtime.input();
            let select = uqm_engine::input_port::frames::KEY_MENU_SELECT as usize;
            let press = self.ready && !self.chosen;
            if self.ready && self.chosen {
                cx.world.set_activity(cx.world.activity() | 0x4000);
            }
            self.chosen |= press;
            input.set_menu_key(select, press);
            input.advance(input.immediate(), input.immediate(), 0);
            Injected::default()
        }
        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            match view {
                CheckpointView::CommunicationResponses { count, .. } => {
                    self.seen.push(Seen::Offered(*count));
                }
                CheckpointView::ResponsesReady(ready) => {
                    self.ready = *ready;
                    self.seen.push(Seen::Ready(*ready));
                }
                _ => {}
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }
    fn offer_next(comm: &mut Comm, _: &mut Cx<'_>, reference: u16) {
        assert_eq!(reference, 61);
        comm.add_response(69, "A A", None);
    }
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::a_conversation_runs_speech_choice_callback_and_speech_through_its_frame_loop"
    )) {
        return;
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            comm.add_response(61, "A", Some(offer_next));
            let input = cx.kernel.input_runtime().input().clone();
            let activity = cx.world.activity();
            let mut player = Player {
                seen: Vec::new(),
                ready: false,
                chosen: false,
            };
            comm.run_input(
                cx,
                &mut Io {
                    observer: &mut player,
                },
                false,
                |comm, cx, io| crate::comm::ffi::rust_do_communication(comm, &input, cx, io) != 0,
            );
            assert!(crate::comm::talk_segue::check_abort_external(cx.world));
            cx.world.set_activity(activity);
            use Seen::{Offered, Ready};
            assert_eq!(
                player.seen,
                [
                    Ready(false),
                    Offered(1),
                    Ready(true),
                    Offered(1),
                    Ready(true),
                    Offered(0),
                    Ready(false),
                    Offered(1),
                    Ready(false),
                    Offered(1),
                    Ready(true),
                ]
            );
            assert_eq!(comm.player_statement.as_c_str(), c"A");
            assert_eq!(
                comm.responses().get(0).map(|entry| entry.reference()),
                Some(69)
            );
            assert!(comm.is_talking_finished());
        });
        cx.world.clock.uninit();
    });
}

#[test]
#[serial_test::serial]
fn response_selection_requests_the_c_one_second_music_fade() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::response_selection_requests_the_c_one_second_music_fade"
    )) {
        return;
    }
    fn selected(_: &mut Comm, _: &mut Cx<'_>, _: u16) {}
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            uqm_engine::test_support::clear_music_fade();
            comm.add_response(61, "A", Some(selected));
            comm.responses_mut().start_display();
            let activity = cx.world.activity();
            crate::comm::talk_segue::select_response(activity, comm)
                .expect("the selected response has a handler");
            assert_eq!(
                uqm_engine::test_support::music_fade_interval(),
                840,
                "C requests a one-second fade when the player selects a response"
            );
        });
        cx.world.clock.uninit();
    });
}

#[test]
#[serial_test::serial]
fn replay_requests_the_c_one_second_background_fade() {
    use uqm_engine::observe::Unobserved;
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::replay_requests_the_c_one_second_background_fade"
    )) {
        return;
    }
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            uqm_engine::test_support::clear_music_fade();
            comm.add_response(61, "A", None);
            comm.responses_mut().start_display();
            comm.set_talking_finished(true);
            let input = cx.kernel.input_runtime().input().clone();
            let left = uqm_engine::input_port::frames::KEY_MENU_LEFT as usize;
            input.set_menu_key(left, true);
            input.advance(input.immediate(), input.immediate(), 0);
            release_left_on_next_sleep();
            let mut observer = Unobserved;
            let mut io = Io {
                observer: &mut observer,
            };
            take_pacing_sleeps();
            crate::comm::ffi::rust_do_communication(comm, &input, cx, &mut io);
            assert!(
                !RELEASE_LEFT_ON_SLEEP.with(Cell::get),
                "the scripted replay input release ran during pacing"
            );
            input.set_menu_key(left, false);
            input.advance(input.immediate(), input.immediate(), 0);
            let during_replay: Vec<_> = take_pacing_sleeps()
                .into_iter()
                .map(|(_, interval)| interval)
                .collect();
            assert!(
                during_replay.contains(&840),
                "the replay frame observes C's 840-tick background fade"
            );
        });
        cx.world.clock.uninit();
    });
}

#[test]
#[serial_test::serial]
fn response_phase_paces_against_the_saved_frame_deadline() {
    use uqm_engine::observe::Unobserved;
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::response_phase_paces_against_the_saved_frame_deadline"
    )) {
        return;
    }
    fn selected(_: &mut Comm, _: &mut Cx<'_>, _: u16) {}
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            comm.add_response(61, "A", Some(selected));
            comm.set_talking_finished(true);
            let input = cx.kernel.input_runtime().input().clone();
            input.advance(input.immediate(), input.immediate(), 0);
            let mut observer = Unobserved;
            let mut io = Io {
                observer: &mut observer,
            };
            take_pacing_sleeps();

            // Frame 1: hail zeroed the saved deadline, so it is already due.
            crate::comm::ffi::rust_do_communication(comm, &input, cx, &mut io);
            let frame_one = take_pacing_sleeps();
            assert_eq!(
                frame_one.iter().map(|(d, _)| *d).collect::<Vec<_>>(),
                [0],
                "the initial response frame sleeps until the zeroed saved deadline"
            );
            let saved_after_one = comm.next_response_deadline;
            assert!(
                saved_after_one > 0,
                "frame one sets the next saved deadline"
            );

            // Frame 2 (timely): the frame sleeps until the deadline frame one saved.
            crate::comm::ffi::rust_do_communication(comm, &input, cx, &mut io);
            let frame_two = take_pacing_sleeps();
            assert_eq!(
                frame_two.iter().map(|(d, _)| *d).collect::<Vec<_>>(),
                [saved_after_one],
                "a timely next frame sleeps until the saved deadline"
            );

            // Frame 3 (overrun): work ran past the saved deadline. The frame
            // must still sleep on the saved value (no fresh wait), then advance it.
            comm.next_response_deadline = 0;
            let before_overrun = crate::comm::talk_segue::c_bridge::clock::now_ticks();
            crate::comm::ffi::rust_do_communication(comm, &input, cx, &mut io);
            let frame_three = take_pacing_sleeps();
            assert_eq!(
                frame_three.iter().map(|(d, _)| *d).collect::<Vec<_>>(),
                [0],
                "an overrunning frame still sleeps on the stale saved deadline"
            );
            assert!(
                comm.next_response_deadline > before_overrun,
                "an overrunning frame re-anchors the deadline past the current clock"
            );
        });
        cx.world.clock.uninit();
    });
}

#[test]
#[serial_test::serial]
fn response_selection_scrolls_the_highlight_into_a_tall_list_window() {
    use crate::comm::response::MAX_RESPONSES;
    use uqm_engine::observe::Unobserved;
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::response_selection_scrolls_the_highlight_into_a_tall_list_window"
    )) {
        return;
    }
    fn selected(_: &mut Comm, _: &mut Cx<'_>, _: u16) {}
    with_fixture(|game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        let mut battle = Battle::new();
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        converse(&mut cx, DialogueKind::Arilou, |comm, cx| {
            // Two of these words exceed the response width in the fixture font.
            // Seven four-line responses fit; the final ten-line response overflows.
            let word = "2".repeat(60);
            let short = [word.as_str(); 4].join(" ");
            let long = [word.as_str(); 10].join(" ");
            for reference in 1..=MAX_RESPONSES {
                let text = if reference == MAX_RESPONSES {
                    &long
                } else {
                    &short
                };
                assert!(comm.add_response(reference as u16, text, Some(selected)));
            }
            comm.responses_mut().start_display();
            comm.set_talking_finished(true);
            let input = cx.kernel.input_runtime().input().clone();
            let down = uqm_engine::input_port::frames::KEY_MENU_DOWN as usize;
            let mut observer = Unobserved;
            let mut io = Io {
                observer: &mut observer,
            };
            for _ in 1..MAX_RESPONSES {
                input.set_menu_key(down, true);
                input.advance(input.immediate(), input.immediate(), 0);
                crate::comm::ffi::rust_do_communication(comm, &input, cx, &mut io);
                input.set_menu_key(down, false);
                input.advance(input.immediate(), input.immediate(), 0);
            }
            let selected = comm.responses().selected() as u8;
            assert_eq!(usize::from(selected), MAX_RESPONSES - 1);
            let top = comm.top_response.unwrap_or(0);
            assert_eq!(top, selected, "C scrolls the selected response to the top");
            assert!(top > 0, "the tall response list has scrolled");
        });
        cx.world.clock.uninit();
    });
}

#[test]
#[serial_test::serial]
fn starbase_choice_finishes_the_live_sale_before_publishing_speech_and_responses() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::starbase_choice_finishes_the_live_sale_before_publishing_speech_and_responses"
    )) {
        return;
    }

    use uqm_engine::input::frames::{InputState, KEY_MENU_CANCEL, KEY_MENU_SELECT};
    use uqm_engine::observe::{CheckpointView, Injected, Presented};
    use uqm_engine::world::activity::activity_flags::CHECK_ABORT;

    #[derive(Clone, Copy)]
    enum Interrupt {
        None,
        Skip,
        Abort,
    }
    struct SaleObserver {
        interrupt: Interrupt,
        samples: Vec<(u32, u16, u32)>,
        published: Vec<usize>,
    }
    impl Observer for SaleObserver {
        fn input_admitted(&mut self, view: &InputView, cx: &mut Cx<'_>) -> Injected {
            if *view == InputView::BeforeUpdate {
                let runtime = cx.kernel.input_runtime();
                let now = runtime.now();
                self.samples.push((
                    now,
                    cx.world.data.flagship.total_element_mass,
                    cx.world.data.flagship.res_units,
                ));
                assert_eq!(cx.world.story_state(StoryKey::LIGHT_MINERAL_LOAD), 0);
                assert!(uqm_engine::sound::trackplayer::subtitle_history().is_empty());
                let mut keys = InputState::default();
                // Interrupt after the first animated unit is displayed and paid.
                if cx.world.data.flagship.res_units == 43 {
                    match self.interrupt {
                        Interrupt::None => {}
                        Interrupt::Skip => keys.menu[KEY_MENU_CANCEL as usize] = 1,
                        Interrupt::Abort => {
                            cx.world.set_activity(cx.world.activity() | CHECK_ABORT)
                        }
                    }
                }
                runtime.input().advance(keys, keys, now);
            }
            Injected::default()
        }
        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            if let CheckpointView::CommunicationResponses { count, .. } = view {
                self.published.push(*count);
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }

    with_fixture(|game, art| {
        game.kernel
            .configuration
            .update_preferences(|options| options.subtitles = 1);
        game.kernel.using_speech = 1;
        for interrupt in [Interrupt::None, Interrupt::Skip, Interrupt::Abort] {
            campaign(&game.kernel.renderer, &mut game.world, art, &[]);
            game.world.data.flagship.element_amounts = [3, 0, 1, 0, 0, 0, 0, 0];
            game.world.data.flagship.total_element_mass = 4;
            game.world.data.game.element_worth = [2, 3, 5, 7, 11, 13, 17, 19];
            game.world.data.flagship.res_units = 41;
            game.with_context(|cx| {
                converse(cx, DialogueKind::Starbas, |comm, cx| {
                    let table =
                        ConversationTable::load(&cx.kernel.content(), c"fixture.starbase.sale")
                            .unwrap();
                    comm.set_conversation_phrases(Some(table));
                    assert!(crate::comm::hail::start_dialogue(comm, cx));
                    comm.set_talking_finished(true);
                    let offered = comm
                        .responses()
                        .responses()
                        .iter()
                        .position(|response| response.reference() == 234)
                        .expect("sale offer");
                    assert!(comm.responses_mut().select(offered as i32));
                    let runtime = cx.kernel.input_runtime();
                    let started = runtime.now();
                    let mut keys = InputState::default();
                    keys.menu[KEY_MENU_SELECT as usize] = 1;
                    runtime.input().advance(keys, keys, started);
                    let mut observer = SaleObserver {
                        interrupt,
                        samples: Vec::new(),
                        published: Vec::new(),
                    };
                    let mut io = Io {
                        observer: &mut observer,
                    };
                    assert_eq!(
                        crate::comm::ffi::rust_do_communication(comm, runtime.input(), cx, &mut io),
                        1
                    );
                    assert_eq!(cx.world.data.flagship.element_amounts, [0; 8]);
                    assert_eq!(cx.world.data.flagship.total_element_mass, 0);
                    assert_eq!(cx.world.data.flagship.res_units, 52);
                    assert_eq!(cx.world.story_state(StoryKey::LIGHT_MINERAL_LOAD), 1);
                    assert_eq!(
                        cx.world.activity() & CHECK_ABORT != 0,
                        matches!(interrupt, Interrupt::Abort)
                    );
                    assert!(!comm.is_talking_finished());
                    let speech = uqm_engine::sound::trackplayer::subtitle_history();
                    assert_eq!(speech.len(), 2);
                    assert!(speech[0].text.to_bytes().starts_with(b"Sale starts"));
                    assert_eq!(speech[1].text.as_c_str(), c"Sale ends");
                    assert!(comm
                        .responses()
                        .responses()
                        .iter()
                        .all(|r| r.reference() != 234));
                    assert_eq!(&observer.published[1..], &[0, comm.responses().count()]);
                    let removed = observer
                        .samples
                        .iter()
                        .find(|(_, mass, _)| *mass < 4)
                        .unwrap()
                        .0;
                    assert!(removed.wrapping_sub(started) >= 420);
                    assert!(
                        observer
                            .samples
                            .iter()
                            .any(|&(_, mass, ru)| (mass, ru) == (3, 41)),
                        "remove before the next frame pays"
                    );
                    assert_eq!(
                        observer
                            .samples
                            .iter()
                            .any(|&(_, mass, ru)| (mass, ru) == (2, 45)),
                        matches!(interrupt, Interrupt::None)
                    );
                    let cleared = observer
                        .samples
                        .iter()
                        .find(|(_, _, ru)| *ru == 52)
                        .unwrap()
                        .0;
                    assert!(runtime.now().wrapping_sub(cleared) >= 390); // One sampled frame can lag the payout.
                });
                cx.world.clock.uninit();
            });
        }
    });
}

#[test]
#[serial_test::serial]
fn victory_credits_keep_presenting_across_outtakes_and_stop_on_live_abort() {
    if !uqm_engine::test_support::native_process::own_graphics_process(concat!(
        module_path!(),
        "::victory_credits_keep_presenting_across_outtakes_and_stop_on_live_abort"
    )) {
        return;
    }

    use crate::comm::dispatch::{Conversation, WON_LAST_BATTLE};
    use uqm_engine::graphics::{context::ContextLease, drawable::ContextFrame, geometry::Point};
    use uqm_engine::input::InputFrameHook;
    use uqm_engine::observe::{CheckpointView, Injected, Presented};
    use uqm_engine::world::activity::activity_flags::CHECK_ABORT;

    #[derive(Default)]
    struct OuttakeObserver {
        dispatched: Vec<u32>,
        framing: bool,
        marked: bool,
        presented: Vec<u32>,
        ended: usize,
        started_credits: bool,
        ready_credits: bool,
    }
    impl Observer for OuttakeObserver {
        fn input_admitted(&mut self, view: &InputView, cx: &mut Cx<'_>) -> Injected {
            if !self.framing {
                return Injected::default();
            }
            if matches!(view, InputView::AfterUpdate(_)) && !self.marked {
                assert_eq!(cx.kernel.configuration.preferences().subtitles, 1);
                assert!(cx.kernel.input_runtime().input().callback().is_none());
                // The fixture credits background paints the origin white.
                let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
                screen.fill_rectangle(
                    crate::ui::rgb15(31, 0, 0),
                    uqm_engine::graphics::geometry::Rect {
                        corner: Point { x: 0, y: 0 },
                        extent: uqm_engine::graphics::geometry::Extent {
                            width: 1,
                            height: 1,
                        },
                    },
                );
                self.marked = true;
            } else if matches!(view, InputView::BeforeUpdate) && self.presented.len() == 2 {
                cx.world.set_activity(cx.world.activity() | CHECK_ABORT);
            }
            Injected::default()
        }

        fn simulation(&mut self, cx: &Cx<'_>, boundary: &str) {
            if boundary == "input-loop"
                && self.framing
                && self.marked
                && self.presented.len() < self.dispatched.len()
            {
                let screen = ContextLease::require(&cx.kernel.renderer, cx.kernel.screen_context);
                screen.flush();
                let pixel = ContextFrame::retain(&cx.kernel.renderer, cx.kernel.screen)
                    .pixel(Point { x: 0, y: 0 });
                assert_eq!((pixel.r, pixel.g, pixel.b), (255, 255, 255));
                self.presented.push(*self.dispatched.last().unwrap());
            }
        }

        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            match *view {
                CheckpointView::DialogueDispatch(id) => self.dispatched.push(id),
                CheckpointView::CommunicationStarted => {
                    self.framing = true;
                    self.marked = false;
                }
                CheckpointView::CommunicationEnded => {
                    self.framing = false;
                    self.ended += 1;
                }
                CheckpointView::CreditsStarted => self.started_credits = true,
                CheckpointView::CreditsReady => self.ready_credits = true,
                _ => {}
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }

    // The live last-replay loop waits on the host clock, not the fixture's sale clock.
    uqm_engine::host::install_test(true);
    // Advance by the longest credits frame delay so a redraw is due even as the scroll slows.
    with_frame_ticks(uqm_engine::time::counter_abi::ONE_SECOND, |game, art| {
        campaign(&game.kernel.renderer, &mut game.world, art, &[]);
        game.kernel.screen_context = game.kernel.status_context;
        game.world.set_activity(WON_LAST_BATTLE);
        game.kernel
            .configuration
            .update_preferences(|p| p.subtitles = 0);
        let runtime = game.kernel.input_runtime();
        let restored = std::rc::Rc::new(std::cell::Cell::new(false));
        let marker = restored.clone();
        runtime
            .input()
            .install_callback(InputFrameHook::new(move |_, _| marker.set(true)));
        let mut observer = OuttakeObserver::default();
        game.with_context(|cx| {
            crate::front_end::credits::credits(
                cx,
                &mut Io {
                    observer: &mut observer,
                },
                true,
            );
            assert_eq!(cx.world.activity(), WON_LAST_BATTLE | CHECK_ABORT);
            assert_eq!(cx.kernel.configuration.preferences().subtitles, 0);
            cx.world.clock.uninit();
        });
        let expected = [
            Conversation::Zoqfotpik.external_id(),
            Conversation::TalkingPet.external_id(),
        ];
        assert_eq!(observer.dispatched, expected);
        assert_eq!(observer.presented, expected);
        assert_eq!(observer.ended, 2);
        assert!(observer.started_credits && !observer.ready_credits);
        assert!(!restored.get(), "enclosing hook stayed suspended");
        let input = runtime.input();
        input
            .callback()
            .expect("enclosing hook restored")
            .call(&mut |_| {}, input.controls());
        assert!(restored.get());
        input.clear_callback();
    });
}
