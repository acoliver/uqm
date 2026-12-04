#![forbid(unsafe_code)]
#[path = "support/native_game.rs"]
mod native_game;

use uqm_engine as engine;
use uqm_engine::battle::Battle;
use uqm_engine::battle::Cx;
use uqm_engine::graphics;
use uqm_engine::test_support::campaign_display as campaign_display_test;
use uqm_engine::test_support::native_process;
use uqm_engine::Game;
use uqm_engine::StoryKey;
use uqm_modes::comm::dispatch::{finish_dialogue, race_descriptor, Conversation};
use uqm_modes::comm::hail::start_dialogue;
use uqm_modes::comm::locdata::SessionData;
use uqm_modes::comm::Comm;

#[test]
#[serial_test::serial]
fn missing_player_font_aborts_resource_admission() -> Result<(), Box<dyn std::error::Error>> {
    if !native_process::own_graphics_process("missing_player_font_aborts_resource_admission") {
        return Ok(());
    }
    let mut game = native_game::game();
    let display = campaign_display_test::CampaignDisplay::install(&mut game)?;
    game.kernel.space_context = game.kernel.status_context;
    let space =
        graphics::context::ContextLease::require(&game.kernel.renderer, game.kernel.space_context);
    let mut comm = Comm::new();
    let error = uqm_modes::comm::hail::prepare(&mut comm, &game.world, &game.kernel, (320, 240))
        .unwrap_err();
    let asset = error
        .downcast_ref::<uqm_engine::resource::AssetLoadError>()
        .unwrap();
    assert_eq!(asset.key, "font.player");
    assert!(comm.comm_data().is_none());
    drop(comm);
    drop(space);
    display.finish(game);
    Ok(())
}

#[test]
#[serial_test::serial]
fn descriptor_factories_return_independent_values_and_reselect_variants() {
    let mut game = Game::new();
    game.world.story = Some(uqm_engine::state::game_state::StoryState::new());
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut comm = Comm::new();
    comm.init().unwrap();
    let mut first: SessionData = race_descriptor(&mut comm, &mut cx, Conversation::Slylandro);
    let width = first.definition.alien_text_width;
    let talk = first.definition.alien_talk_desc.start_index;
    first.definition.alien_text_width = width.wrapping_add(1);
    first.definition.alien_talk_desc.start_index = talk.wrapping_add(1);
    let second = race_descriptor(&mut comm, &mut cx, Conversation::Slylandro);
    assert_eq!(second.definition.alien_text_width, width);
    assert_eq!(second.definition.alien_talk_desc.start_index, talk);
    assert_eq!(first.definition.alien_text_width, width.wrapping_add(1));
    assert_eq!(
        second.definition.alien_frame_res.unwrap().to_bytes(),
        b"comm.probe.graphics"
    );

    cx.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 0);
    let commander = race_descriptor(&mut comm, &mut cx, Conversation::Commander);
    cx.world.set_story_state(StoryKey::STARBASE_AVAILABLE, 1);
    let starbase = race_descriptor(&mut comm, &mut cx, Conversation::Commander);
    assert_eq!(
        commander
            .definition
            .conversation_phrases_res
            .unwrap()
            .to_bytes(),
        b"comm.commander.dialogue"
    );
    assert_eq!(
        starbase
            .definition
            .conversation_phrases_res
            .unwrap()
            .to_bytes(),
        b"comm.starbase.dialogue"
    );
    comm.uninit();
}

#[test]
#[serial_test::serial]
fn all_descriptor_factories_initialize_without_loaded_resources() {
    let mut game = Game::new();
    game.world.story = Some(uqm_engine::state::game_state::StoryState::new());
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    let mut comm = Comm::new();
    comm.init().unwrap();
    for conversation in 0..=25 {
        let descriptor = race_descriptor(
            &mut comm,
            &mut cx,
            Conversation::try_from(conversation).unwrap(),
        );
        assert!(descriptor.definition.alien_frame_res.is_some());
        assert!(descriptor.definition.conversation_phrases_res.is_some());
        assert!(descriptor.script().is_some());
    }
    cx.world
        .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, 1 << 7);
    let home = race_descriptor(&mut comm, &mut cx, Conversation::Spathi);
    assert_eq!(
        home.definition.alien_frame_res.unwrap().to_bytes(),
        b"comm.safeones.graphics"
    );
    comm.uninit();
}

fn respond(
    comm: &mut Comm,
    cx: &mut Cx<'_>,
    path: &[u16],
) -> Result<(), Box<dyn std::error::Error>> {
    for &reference in path {
        let choice = comm
            .responses()
            .responses()
            .iter()
            .find(|entry| entry.reference() == reference)
            .and_then(|entry| entry.selection())
            .ok_or_else(|| format!("response {reference} was not offered"))?;
        comm.clear_responses();
        choice.dispatch(
            comm,
            cx,
            &mut uqm_engine::observe::Io {
                observer: &mut uqm_engine::observe::Unobserved,
            },
        );
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn live_callbacks_keep_the_supplied_session_and_phrase_owner(
) -> Result<(), Box<dyn std::error::Error>> {
    if !native_process::own_graphics_process(
        "live_callbacks_keep_the_supplied_session_and_phrase_owner",
    ) {
        return Ok(());
    }
    let mut game = native_game::game();
    let mut result = Ok(());
    let display = campaign_display_test::CampaignDisplay::install_prepared(
        &mut game,
        |_content| {},
        |game| {
            result = (|| -> Result<(), Box<dyn std::error::Error>> {
                game.kernel.space_context = game.kernel.status_context;
                game.kernel.radar_context = game.kernel.status_context;
                game.kernel.screen_context = game.kernel.status_context;
                game.kernel.activity_frame = game.kernel.screen;
                game.kernel.star_con_font = game.kernel.tiny_font;
                let frames =
                    graphics::drawable::LoadedDrawable::create(&game.kernel.renderer, 8, 1, 1, 100)
                        .ok_or("missing panel frames")?;
                game.kernel.flag_stat_frame =
                    frames.lease().frame(0).ok_or("missing panel frame")?;
                game.kernel.font_grad_frame = game.kernel.flag_stat_frame;
                game.kernel.misc_data_frame = game.kernel.flag_stat_frame;
                game.world.retain_fleet_resources(
                    0,
                    engine::battle::link_queue::ShipPickerResources::new(
                        None,
                        engine::battle::frames::FrameSelection::retain(
                            &game.kernel.renderer,
                            game.kernel.flag_stat_frame,
                        ),
                    ),
                );
                game.world.story = Some(uqm_engine::state::game_state::StoryState::new());
                game.world.clock.init();
                let mut fleets = game.world.avail_races();
                for _ in 0..=6 {
                    let id = fleets.alloc().ok_or("missing fleet slot")?;
                    fleets.get_mut(id).crew_level = 10;
                    fleets.put(id);
                }
                let mut battle = Battle::new();
                let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
                for variant in [0, 1] {
                    cx.world
                        .set_story_state(StoryKey::STARBASE_AVAILABLE, variant);
                    cx.world
                        .set_story_state(StoryKey::GLOBAL_FLAGS_AND_DATA, variant << 7);
                    cx.world.set_story_state(StoryKey::STARBASE_MONTH, 2);
                    cx.world.set_story_state(StoryKey::STARBASE_DAY, 17);
                    for conversation in 0..=25 {
                        cx.kernel.set_status_message_mode(2);
                        cx.world.set_activity(4);
                        cx.world.set_story_state(StoryKey::FOUND_PLUTO_SPATHI, 1);
                        cx.world.set_story_state(StoryKey::SHOFIXTI_STACK2, 3);
                        cx.world.set_story_state(StoryKey::MAIDENS_ON_SHIP, 1);
                        cx.world.set_story_state(StoryKey::SLYLANDRO_PROBE_ID, 3);
                        cx.world.set_story_state(StoryKey::MELNORME_YACK_STACK2, 5);
                        cx.world.set_story_state(StoryKey::MELNORME_YACK_STACK1, 1);
                        cx.world.set_story_state(StoryKey::MELNORME_CREDIT0, 255);
                        cx.world.data.flagship.element_amounts[0] = 1;
                        cx.world.data.flagship.total_element_mass = 1;
                        cx.world.data.game.element_worth[0] = 3;
                        cx.world.data.game.module_cost[10] = 0;
                        if (conversation, variant) == (13, 1) {
                            cx.world.data.flagship.module_slots[..4]
                                .fill(uqm_modes::starbase::sis_modules::ModuleType::CrewPod as u8);
                            cx.world.data.flagship.crew_enlisted = 200;
                            cx.world.data.game.crew_cost = 5;
                            cx.world
                                .set_story_state(StoryKey::CREW_SOLD_TO_DRUUGE0, 100);
                        }
                        let mut comm = Comm::with_options(uqm_modes::comm::CommOptions {
                            oscilloscope: false,
                            slider: false,
                            ..Default::default()
                        });
                        let mut descriptor = race_descriptor(
                            &mut comm,
                            &mut cx,
                            Conversation::try_from(conversation).unwrap(),
                        );
                        descriptor.definition.alien_frame_res = Some(c"fixture.comm.graphics");
                        descriptor.definition.alien_font_res = Some(c"fixture.comm.font");
                        descriptor.definition.alien_colormap_res = None;
                        descriptor.definition.alien_song_res = None;
                        descriptor.definition.alien_alt_song_res = None;
                        descriptor.definition.conversation_phrases_res = None;
                        let phrases =
                            uqm_engine::strings::owned_table::LoadedTextTable::fixture(vec![
                                b"A\0"
                                    .to_vec(
                                    );
                                2048
                            ]);
                        let admitted_text = phrases.text(0).ok_or("missing phrase text")?.as_ptr();
                        comm.install_descriptor(descriptor);
                        uqm_modes::comm::hail::prepare(&mut comm, cx.world, cx.kernel, (320, 240))
                            .map_err(|error| error as Box<dyn std::error::Error>)?;
                        comm.set_conversation_phrases(Some(phrases.into()));
                        assert!(start_dialogue(&mut comm, &mut cx));
                        // References below are the actual scripts' offered phrase indices.
                        let path: &[u16] = match (conversation, variant) {
                            (2, 1) => &[234],                                   // HAVE_MINERALS
                            (5, _) => &[58, 66, 70], // IMPORTANT_DUTY, PROCREATING_WILDLY, FEMALES
                            (6, 0) => &[4, 29, 31, 37, 43, 47, 56, 48, 59, 61], // Fwiffo recruitment
                            (12, _) => &[17, 111, 151, 195], // GET_ON_WITH_BUSINESS through BUY_NEW_TECH
                            (13, 1) => &[75, 26, 78, 77, 81, 73], // Buy artifact and fuel, then leave
                            (16, _) => &[28], // WE_ARE_US_4, including the coordinate splice
                            _ => &[],
                        };
                        respond(&mut comm, &mut cx, path)?;
                        match (conversation, variant) {
                            (2, 1) => assert_eq!(cx.world.data.flagship.total_element_mass, 0),
                            (5, _) => {
                                assert_eq!(cx.world.story_state(StoryKey::SHOFIXTI_RECRUITED), 1)
                            }
                            (6, 0) => assert_eq!(cx.world.built_ships_ref().count(), 1),
                            (12, _) => assert_eq!(cx.world.data.game.module_cost[10], 80),
                            (13, 1) => {
                                assert_eq!(cx.world.story_state(StoryKey::ARTIFACT_2_ON_SHIP), 1);
                                assert_eq!(
                                    cx.world.story_state(StoryKey::CREW_SOLD_TO_DRUUGE0),
                                    210
                                );
                                assert_eq!(cx.world.story_state(StoryKey::CREW_SOLD_TO_DRUUGE1), 0);
                                assert_eq!(cx.world.data.flagship.crew_enlisted, 90);
                                assert_eq!(cx.world.data.game.crew_cost, 12);
                            }
                            (16, _) => {
                                assert_eq!(cx.world.story_state(StoryKey::PROBE_EXHIBITED_BUG), 1)
                            }
                            _ => {}
                        }
                        finish_dialogue(&mut comm, &mut cx);
                        comm.comm_data().ok_or("session data missing")?;
                        let retained = comm
                            .conversation_phrases()
                            .ok_or("session phrases missing")?;
                        assert_eq!(retained.len(), 2048);
                        assert_eq!(
                            retained
                                .phrase(0)
                                .and_then(|phrase| phrase.text)
                                .ok_or("session phrase missing")?
                                .as_ptr(),
                            admitted_text
                        );
                        uqm_modes::comm::hail::finish(&mut comm, &mut cx);
                        comm.uninit();
                    }
                }
                drop(battle);
                Ok(())
            })();
        },
    )?;
    result?;
    display.finish(game);
    Ok(())
}

fn run_production_intro_modes(game: &mut Game) -> Result<(), Box<dyn std::error::Error>> {
    game.kernel.space_context = game.kernel.status_context;
    game.kernel.radar_context = game.kernel.status_context;
    let activity = graphics::drawable::LoadedDrawable::create(&game.kernel.renderer, 6, 8, 6, 10)
        .ok_or("missing activity frame")?;
    game.kernel.activity_frame = activity.first_frame();
    let space =
        graphics::context::ContextLease::require(&game.kernel.renderer, game.kernel.space_context);
    space.set_frame(graphics::drawable::ContextFrame::retain(
        &game.kernel.renderer,
        game.kernel.screen,
    ));
    let mut battle = Battle::new();
    {
        let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
        for mode in 0..=3 {
            let mut comm = Comm::with_options(uqm_modes::comm::CommOptions {
                oscilloscope: false,
                slider: false,
                ..Default::default()
            });
            comm.install_descriptor(SessionData::new(
                uqm_modes::comm::races::descriptor::CommDescriptor {
                    alien_frame_res: Some(c"fixture.comm.graphics"),
                    alien_font_res: Some(c"fixture.comm.font"),
                    alien_text_width: 100,
                    ..Default::default()
                },
            ));
            comm.set_intro_transition(uqm_modes::comm::CommIntroMode::from(mode), 84);
            uqm_modes::comm::hail::prepare(&mut comm, cx.world, cx.kernel, (320, 240))
                .map_err(|error| error as Box<dyn std::error::Error>)?;
            assert_eq!(cx.kernel.renderer.batch_depth(), 1);
            assert_eq!(comm.intro_mode() as u32, mode);
            if mode == 3 {
                cx.kernel.renderer.fade_screen(254, 0);
                assert_eq!(cx.kernel.renderer.fade_amount(), 0);
            }
            cx.world.last_activity |= 0x1000;
            let started = engine::host::now_ticks();
            uqm_modes::comm::talk_segue::alien_talk_first_call_init(&mut comm, &mut cx);
            assert_eq!(cx.kernel.renderer.batch_depth(), 0);
            assert_eq!(comm.intro_mode(), uqm_modes::comm::CommIntroMode::Default);
            assert_eq!(cx.world.last_activity & 0x1000, 0);
            assert!(comm.speech_graphics().is_initialized());
            if mode == 3 {
                assert_eq!(cx.kernel.renderer.fade_amount(), 0);
                let input = cx.kernel.input_runtime();
                engine::threading::pacing::linked::sleep_thread(
                    &cx.kernel.renderer,
                    input.input(),
                    42,
                );
                assert_eq!(cx.kernel.renderer.fade_amount(), 127);
                engine::threading::pacing::linked::sleep_thread(
                    &cx.kernel.renderer,
                    input.input(),
                    42,
                );
                assert_eq!(cx.kernel.renderer.fade_amount(), 255);
            } else {
                assert!(engine::host::now_ticks().wrapping_sub(started) >= 840 * 31 / 60);
            }
            cx.kernel.renderer.flush();
            let pixel = space
                .target()
                .pixel(graphics::geometry::Point { x: 8, y: 11 });
            assert_eq!((pixel.r, pixel.g, pixel.b), (180, 0, 0));
            uqm_modes::comm::hail::finish(&mut comm, &mut cx);
            assert_eq!(cx.kernel.renderer.batch_depth(), 0);
        }
    }
    drop(space);
    drop(activity);
    Ok(())
}

#[test]
#[serial_test::serial]
fn production_intro_modes_release_the_batch_reset_mode_and_complete_the_selected_effect() {
    if !native_process::own_graphics_process(
        "production_intro_modes_release_the_batch_reset_mode_and_complete_the_selected_effect",
    ) {
        return;
    }
    engine::host::install_test(true);
    let mut game = native_game::game();
    // The fixture content directory only exists while the display is being
    // prepared, so the player and alien fonts must be admitted inside it.
    let mut result = Ok(());
    let display = campaign_display_test::CampaignDisplay::install_prepared(
        &mut game,
        |_content| {},
        |game| result = run_production_intro_modes(game),
    )
    .unwrap();
    result.unwrap();
    display.finish(game);
}
