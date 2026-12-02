use super::Application;
use crate::mainloop::types::{activity_flags, ActivityValue};
use crate::mainloop::MainLoopError;
use std::sync::Arc;
use uqm_engine::battle::{Battle, Cx};
use uqm_engine::observe::{CheckpointView, Io, Observer};
use uqm_engine::world::campaign::{self as state_machine, ActivityDecision, BreakAction};
#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;

/// Run initialization, the campaign loop and subsystem teardown on the game thread.
pub fn run(
    application: &mut Application,
    arguments: &[String],
    parsed: &crate::mainloop::options::ParsedOptions,
) -> i32 {
    let runtime = application.game.kernel.input_runtime();
    let observer = application.observer().cloned();
    let run_observer = observer.clone();
    let mut services = super::services::Services::new(&mut application.game);
    let result = (|| {
        crate::mainloop::startup::initialize(
            &mut services,
            runtime.input(),
            parsed,
            arguments,
            observer,
        )?;
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::PreparedAdmitted,
        );
        let prepared = services
            .prepared
            .as_mut()
            .unwrap_or_else(|| panic!("launch directories not prepared"));
        services
            .game
            .kernel
            .install_save_slots(crate::savegame::live::slots(prepared.saves.clone()));
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::AudioAcquireStarted,
        );
        services.audio = Some(
            uqm_engine::sound::audio_init::init_audio(services.platform).map_err(|error| {
                log::error!("{error}");
                1
            })?,
        );
        #[cfg(test)]
        if crate::mainloop::launch_probe::checkpoint(
            &services.game.kernel.renderer,
            crate::mainloop::launch_probe::Event::AudioAcquired,
        ) {
            return Err(1);
        }
        // Kernel admission can acquire a screen or catalog before returning an error.
        services.kernel = true;
        #[cfg(test)]
        crate::mainloop::launch_probe::record(
            crate::mainloop::launch_probe::Event::KernelAdmissionStarted,
        );
        if crate::game_init::kernel_abi::load_kernel(
            &mut services.game.kernel,
            &mut services.game.world,
            prepared,
        ) == 0
        {
            return Err(1);
        }
        #[cfg(test)]
        {
            if crate::mainloop::launch_probe::checkpoint(
                &services.game.kernel.renderer,
                crate::mainloop::launch_probe::Event::KernelAcquired,
            ) {
                return Err(1);
            }
            if crate::mainloop::launch_probe::stop_after_kernel() {
                return Ok(());
            }
        }
        run_game(services.game, run_observer, prepared).map_err(|error| {
            log::error!("app::run: fatal error: {error}");
            1
        })
    })();
    let finished = services.finish();
    if let Err(error) = &finished {
        log::error!("Service finalization failed: {error}");
    }
    if result.is_ok() && finished.is_ok() {
        0
    } else {
        1
    }
}

fn run_game(
    game: &mut uqm_engine::Game,
    observer: Option<Arc<crate::automation::AutomationObserver>>,
    prepared: &mut crate::mainloop::startup::Prepared,
) -> Result<(), MainLoopError> {
    let mut battle = Battle::new();
    let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
    cx.world.set_activity(0);
    let runtime = cx.kernel.input_runtime();
    let mut input_observer = runtime.observer();
    let mut io = Io {
        observer: input_observer.as_mut(),
    };
    crate::mainloop::lifecycle_abi::uqm_splash_with_bg_init_kernel(&mut cx, &mut io);
    let mut ordinal = 0_u32;
    loop {
        let start = {
            let mut menu = crate::mainloop::restart_menu::restart_ops::RestartMenu::default();
            let mut host = RestartServices { prepared };
            let mut operations = menu.operations(&mut cx, &mut io, &mut host);
            crate::mainloop::restart_menu::orchestration::start_game_impl(&mut operations)
        };
        let Some(start) = start else {
            break;
        };
        ordinal = ordinal
            .checked_add(1)
            .unwrap_or_else(|| panic!("campaign ordinal exhausted"));
        log::info!(
            "RUST_CAMPAIGN_ADMIT ordinal={ordinal} choice={:?} current={:#x} history={:#x}",
            start.choice,
            cx.world.activity(),
            cx.world.last_activity
        );
        run_campaign(&mut cx, &mut io, observer.as_ref(), ordinal)?;
        log::info!("RUST_CAMPAIGN_RETIRED ordinal={ordinal} history={:#x} initialized={} events={} ticks={} rate={} resources={:?} inputs={}",
            cx.world.last_activity, cx.world.clock.initialized(), cx.world.clock.events_ref().count(), cx.world.clock.phase.tick_count, cx.world.clock.phase.day_in_ticks,
            cx.world.campaign_resource_counts(), cx.kernel.player_input.iter().any(Option::is_some));
    }
    Ok(())
}

struct RestartServices<'a> {
    prepared: &'a mut crate::mainloop::startup::Prepared,
}

impl crate::mainloop::restart_menu::restart_ops::RestartHost for RestartServices<'_> {
    fn melee(&mut self, cx: &mut Cx<'_>, io: &mut Io<'_>) {
        let config = self.prepared.config.clone();
        let teams = self.prepared.teams.clone();
        uqm_modes::supermelee::native::menu::live::melee(cx, io, config, teams);
    }
    fn setup(
        &mut self,
        cx: &mut Cx<'_>,
        io: &mut Io<'_>,
        context: uqm_engine::graphics::context::ContextLease,
        font: uqm_engine::graphics::font::FontLease,
    ) {
        use uqm_modes::front_end::setupmenu::{setup_menu, SetupConfiguration, SetupResources};
        let runtime = uqm_engine::configuration::runtime::RuntimeSettings::capture(&context);
        let resources = SetupResources::load(&cx.kernel.content(), context, font);
        let configuration = SetupConfiguration {
            input: cx.kernel.input_runtime().input().clone(),
            runtime,
            settings: &mut self.prepared.settings,
            bindings: &mut self.prepared.bindings,
            directory: self.prepared.config.clone(),
            names: uqm_engine::input_port::templates::input_templates(
                cx.kernel.input_runtime().input(),
            ),
        };
        setup_menu(cx, io, configuration, resources);
    }
    fn credits(&mut self, cx: &mut Cx<'_>, io: &mut Io<'_>, victory: bool) {
        uqm_modes::front_end::credits::credits(cx, io, victory);
    }
    fn free_game_data(&mut self, cx: &mut Cx<'_>) {
        crate::game_init::cleanup::free_game_data(cx);
    }
}

fn initialize_campaign(cx: &mut Cx<'_>) -> Result<(), MainLoopError> {
    cx.kernel.install_player_inputs(None);
    if let Err(error) = uqm_modes::navigation::globals::init_game_structures(cx) {
        cx.kernel.clear_player_inputs();
        return Err(error.into());
    }
    cx.world.clock.init();
    let mut services = uqm_modes::navigation::events::EventServices {
        geometry: uqm_modes::navigation::hyper_units::Geometry::new(cx.screen_dimensions()),
    };
    uqm_modes::navigation::events::schedule_initial_events(cx.world, &mut services);
    Ok(())
}

fn activate_start_scene(
    cx: &mut Cx<'_>,
    observer: Option<&Arc<crate::automation::AutomationObserver>>,
) {
    let Some(observer) = observer else {
        return;
    };
    observer.activate_save_capture();
    let Some(plan) = observer.prepare_start_scene(cx) else {
        return;
    };
    for &(key, value) in plan.game_state {
        cx.world.set_story_state(key, value);
    }
    let screen_context = cx.kernel.screen_context;
    crate::automation::scenario::enter_scene(
        &plan,
        &mut crate::automation::scenario::LinkedSceneEntry {
            renderer: &cx.kernel.renderer,
            world: cx.world,
            screen_context,
        },
    );
    observer.finish_start_scene(&plan);
}

fn run_campaign(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    observer: Option<&Arc<crate::automation::AutomationObserver>>,
    ordinal: u32,
) -> Result<(), MainLoopError> {
    initialize_campaign(cx)?;
    log::info!(
        "RUST_CAMPAIGN_INITIALIZED ordinal={ordinal} resources={:?} events={}",
        cx.world.campaign_resource_counts(),
        cx.world.clock.events_ref().count()
    );
    activate_start_scene(cx, observer);
    loop {
        cx.kernel.set_status_message_mode(1);
        let decision = state_machine::prepare_dispatch(cx.world);
        dispatch(cx, io, decision);
        state_machine::complete_encounter(cx.world, decision);
        uqm_modes::ui::sis::clear_flash(cx.kernel);
        let action = state_machine::finish_dispatch(cx.world);
        if action != BreakAction::Continue && cx.world.data.flagship.crew_enlisted == u16::MAX {
            if let Some(observer) = observer {
                crate::automation::observer::Handle(observer.clone())
                    .checkpoint(&CheckpointView::FlagshipDestroyed);
            }
        }
        match action {
            BreakAction::Continue => {}
            BreakAction::InitBlackUrqCommunication => {
                uqm_modes::comm::dispatch::init_communication(
                    cx,
                    io,
                    uqm_modes::comm::dispatch::Conversation::Blackurq,
                );
                break;
            }
            BreakAction::ClearRestart => {
                cx.world
                    .set_activity(cx.world.activity() & !activity_flags::CHECK_RESTART);
                break;
            }
            BreakAction::JustBreak => break,
        }
        if !state_machine::should_continue(ActivityValue::new(cx.world.activity())) {
            break;
        }
    }
    uqm_engine::sound::heart_ffi::stop_sound();
    cx.world.clock.uninit();
    uqm_modes::navigation::globals::uninit_game_structures(cx);
    cx.kernel.clear_player_inputs();
    Ok(())
}

fn dispatch(cx: &mut Cx<'_>, io: &mut Io<'_>, decision: ActivityDecision) {
    match decision {
        ActivityDecision::InstallBombAtEarth => {
            uqm_modes::ui::starbase::install_bomb_at_earth(cx);
        }
        ActivityDecision::VisitStarBase => {
            uqm_modes::ui::starbase::run_starbase_visit(
                cx,
                io,
                &uqm_modes::ui::MenuServices {
                    communicate: |cx, io, conversation, options| {
                        uqm_modes::comm::dispatch::init_communication_with_options(
                            cx,
                            io,
                            conversation,
                            options,
                        )
                    },
                    game_options: |cx, io| {
                        uqm_modes::front_end::gameopt::game_options(cx, io, None)
                    },
                    ship_spin: uqm_modes::front_end::fmv::do_ship_spin,
                },
            );
        }
        ActivityDecision::RaceCommunication => {
            uqm_modes::comm::dispatch::race_communication(cx, io);
        }
        ActivityDecision::ExploreSolarSystem | ActivityDecision::Battle => {
            cx.kernel.pilot_flash.borrow_mut().reset();
            let rate = if decision == ActivityDecision::ExploreSolarSystem {
                30
            } else {
                5
            };
            cx.world.clock.set_rate(rate);
            if decision == ActivityDecision::ExploreSolarSystem {
                uqm_modes::planets::solarsys::lifecycle::run_explore_solar_sys(cx, io);
            } else {
                use uqm_modes::battle::battle_native::{MatchAdmission, RunningBattle};
                RunningBattle::run_match(
                    cx,
                    io,
                    MatchAdmission::Campaign(Some(crate::mainloop::lifecycle_abi::on_battle_frame)),
                );
            }
        }
    }
}
