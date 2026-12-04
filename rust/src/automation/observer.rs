//! Automation's implementation of the engine's ordered observation boundaries.

use super::{coordinator::AutomationObserver, input_admission, input_ffi};
use std::sync::Arc;
use uqm_engine::battle::Cx;
use uqm_engine::observe::{
    CampaignView, CheckpointView, Injected, InputSetup, InputView, Observer, Presented,
};

pub(crate) struct Handle(pub(crate) Arc<AutomationObserver>);

impl Handle {
    fn admit_reentrant(&self, view: InputView) -> Injected {
        if matches!(view, InputView::Active) {
            return Injected {
                stop: true,
                ..Default::default()
            };
        }
        if matches!(
            view,
            InputView::BeforeUpdate
                | InputView::Nested
                | InputView::AfterUpdate(_)
                | InputView::PendingSpeech
                | InputView::CommunicationCompleted
        ) {
            self.0.reject_reentry();
            return Injected {
                stop: true,
                ..Default::default()
            };
        }
        neutral(view)
    }

    fn admit(
        &mut self,
        view: &InputView,
        world: &Option<CampaignView>,
        setup: &mut input_admission::Target<'_>,
    ) -> Injected {
        let mut capture = || {
            world
                .as_ref()
                .unwrap_or_else(|| panic!("input admission without a campaign view"))
                .clone()
        };
        let stop = match *view {
            InputView::BeforeUpdate | InputView::Nested => {
                let coordinator = self.0.clone();
                input_ffi::service_input(
                    &coordinator,
                    &mut capture,
                    *view == InputView::Nested,
                    setup,
                    self,
                ) != 0
            }
            InputView::AfterUpdate(activity) => {
                input_ffi::after_input_update(&self.0, activity) != 0
            }
            InputView::Active => true,
            InputView::PlanetSideBegin => {
                let generation = {
                    let mut sequence = self.0.planet_side_sequence.lock();
                    *sequence = sequence.wrapping_add(1);
                    *sequence
                };
                return Injected {
                    planet_side: Some(uqm_engine::observe_port::planet_side::TripAdmission {
                        generation,
                        fixture: self.0.planet_side_fixtures.lock().take(),
                    }),
                    ..Default::default()
                };
            }
            InputView::MainMenuReady => self.0.process_main_menu_ready(),
            InputView::MenuTransition { from, to } => self.0.process_menu_transition(from, to),
            InputView::QuitSelected => {
                self.0.observe_quit_selected();
                false
            }
            InputView::ReplacesIntroduction => self.0.start_scene_replaces_introduction(),
            InputView::Seed { domain, fallback } => {
                return Injected {
                    stop: false,
                    seed: Some(self.0.seed_value(domain, fallback)),
                    planet_side: None,
                    comm_response: self.0.ui.take_response_request(),
                }
            }
            InputView::PendingSpeech => self
                .0
                .service_and_should_skip_pending_communication_speech(&mut capture, setup),
            InputView::PendingResponse { count } => {
                self.0.pending_communication_response_action(count)
            }
            InputView::ClosingSpeech => self.0.should_skip_communication_closing_speech(),
            InputView::CommunicationCompleted => self
                .0
                .service_communication_completion_boundary(&mut capture, setup),
        };
        Injected {
            stop,
            seed: None,
            planet_side: None,
            comm_response: self.0.ui.take_response_request(),
        }
    }
}

fn neutral(view: InputView) -> Injected {
    Injected {
        seed: match view {
            InputView::Seed { fallback, .. } => Some(fallback),
            _ => None,
        },
        ..Default::default()
    }
}

/// The campaign copy an admission boundary observes, taken before any effect runs.
fn campaign(view: &InputView, cx: &Cx<'_>) -> Option<CampaignView> {
    CampaignView::for_input(*view, || CampaignView::capture(cx))
}

impl Observer for Handle {
    fn input_admitted(&mut self, view: &InputView, cx: &mut Cx<'_>) -> Injected {
        let owner = self.0.clone();
        let Some(_callback) = owner.enter_callback() else {
            return neutral(*view);
        };
        if owner.in_transaction() {
            return self.admit_reentrant(*view);
        }
        let world = campaign(view, cx);
        self.admit(view, &world, &mut input_admission::Supplied { cx })
    }

    fn input_admitted_with_setup(
        &mut self,
        view: &InputView,
        setup: &mut dyn InputSetup,
    ) -> Injected {
        let owner = self.0.clone();
        let Some(_callback) = owner.enter_callback() else {
            return neutral(*view);
        };
        if owner.in_transaction() {
            return self.admit_reentrant(*view);
        }
        let world = input_admission::with_context(setup, |cx| campaign(view, cx));
        self.admit(view, &world, setup)
    }

    fn battle_diagnostics(&self) -> bool {
        self.0
            .enter_callback()
            .is_some_and(|_callback| self.0.native_diagnostics() || self.0.observes_pkunk_rebirth())
    }

    fn battle_tick(&mut self, tick: &uqm_engine::observe::battle::BattleTick) {
        if let Some(_callback) = self.0.enter_callback() {
            if !self.0.in_transaction() {
                self.0.trace_battle_tick(tick);
            }
        }
    }

    fn replacement_gate(&mut self, gate: &uqm_engine::observe::battle::ReplacementGate) {
        if let Some(_callback) = self.0.enter_callback() {
            if !self.0.in_transaction() {
                self.0.trace_replacement_gate(gate);
            }
        }
    }

    fn simulation(&mut self, cx: &Cx<'_>, boundary: &str) {
        self.0.parity_checkpoint(cx, boundary);
    }

    fn checkpoint(&mut self, view: &CheckpointView<'_>) {
        let Some(_callback) = self.0.enter_callback() else {
            return;
        };
        match *view {
            CheckpointView::PlanetSide(snapshot) => {
                self.0.planet_side.lock().clone_from(snapshot);
            }
            CheckpointView::PlanetSideReport(active) => {
                *self.0.planet_side_report.lock() = active;
            }
            CheckpointView::BattleReset => {
                self.0.battle.frames.reset();
                self.0.reset_pkunk_observation();
            }
            CheckpointView::BattleAdvanced => {
                self.0.battle.frames.advance();
                self.0
                    .native_battle_frame_completed(crate::mainloop::types::ActivityValue(
                        self.0.activity.activity(),
                    ));
            }
            CheckpointView::InputSampled(activity) => self.0.parity_input(activity),
            CheckpointView::FlagshipDestroyed => self
                .0
                .battle
                .flagship_destroyed
                .store(true, std::sync::atomic::Ordering::SeqCst),
            view => self.0.observe_ui_checkpoint(view),
        }
    }

    fn presented(&mut self, presented: &mut Presented) {
        presented.stop = self.0.process_present(presented);
    }
}
