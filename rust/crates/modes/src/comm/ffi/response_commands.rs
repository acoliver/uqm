//! Response mutations and their ordered observer notifications.

use crate::comm::Comm;
#[cfg(test)]
use std::ffi::{c_int, CStr};

/// Add a response option, rejecting absent or non-UTF-8 resource text.
/// `func` receives `response_ref` when the response is selected.
#[cfg(test)]
pub fn do_response_phrase(
    comm: &mut Comm,
    response_ref: u16,
    text: Option<&CStr>,
    func: Option<crate::comm::response::ResponseFunc>,
) -> c_int {
    let Some(text) = text else {
        return 0;
    };
    let Ok(text_str) = text.to_str() else {
        return 0;
    };

    c_int::from(comm.add_response(response_ref, text_str, func))
}

/// Clear all responses
pub fn rust_clear_responses(comm: &mut Comm) {
    comm.clear_responses();
}

pub(crate) fn observe_responses(comm: &mut Comm, io: &mut uqm_engine::observe::Io<'_>) {
    let choices = crate::comm::ffi::response_choices(comm);
    io.observer.checkpoint(
        &uqm_engine::observe::CheckpointView::CommunicationResponses {
            count: comm.responses().count(),
            choices: &choices,
        },
    );
}

pub(super) fn deliver_selected(
    comm: &mut Comm,
    cx: &mut uqm_engine::battle::Cx<'_>,
    io: &mut uqm_engine::observe::Io<'_>,
) {
    io.observer.checkpoint(
        &uqm_engine::observe::CheckpointView::CommunicationResponses {
            count: 0,
            choices: &Default::default(),
        },
    );
    io.observer
        .checkpoint(&uqm_engine::observe::CheckpointView::ResponsesReady(false));
    let activity = cx.world.activity();
    if let Some(choice) = crate::comm::talk_segue::select_response(activity, comm) {
        choice.dispatch(comm, cx, io);
        observe_responses(comm, io);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::{
        battle::{Battle, Cx},
        observe::{CheckpointView, Injected, InputView, Io, Observer, Presented},
        Game,
    };

    struct Counts(Vec<usize>);

    impl Observer for Counts {
        fn input_admitted(
            &mut self,
            _: &InputView,
            _: &mut uqm_engine::battle::Cx<'_>,
        ) -> Injected {
            Injected::default()
        }
        fn checkpoint(&mut self, view: &CheckpointView<'_>) {
            if let CheckpointView::CommunicationResponses { count, .. } = view {
                self.0.push(*count);
            }
        }
        fn presented(&mut self, _: &mut Presented) {}
    }

    /// Choosing a response keeps its text as the player's statement, clears
    /// the list before the callback runs and publishes what the callback offers.
    #[test]
    #[serial_test::serial]
    fn selected_callback_releases_state_and_publishes_its_result_to_the_observer() {
        fn callback(comm: &mut Comm, _cx: &mut Cx<'_>, reference: u16) {
            assert_eq!(reference, 17);
            assert_eq!(comm.responses().count(), 0);
            comm.add_response(18, "A A", None);
        }
        crate::comm::sis_graphics_font_tests::with_display(
            concat!(
                module_path!(),
                "::selected_callback_releases_state_and_publishes_its_result_to_the_observer"
            ),
            |comm, _, _| {
                comm.add_response(17, "A", Some(callback));
                comm.responses_mut().start_display();
                comm.responses_mut().select(0);
                let mut game = Game::new();
                let mut battle = Battle::new();
                let mut cx = Cx::new(&mut battle, &mut game.world, &mut game.kernel);
                let mut counts = Counts(Vec::new());
                deliver_selected(
                    comm,
                    &mut cx,
                    &mut Io {
                        observer: &mut counts,
                    },
                );
                assert_eq!(counts.0, [0, 1]);
                assert_eq!(comm.player_statement.as_c_str(), c"A");
                assert_eq!(
                    comm.responses().get(0).map(|entry| entry.reference()),
                    Some(18)
                );
            },
        );
    }
}
