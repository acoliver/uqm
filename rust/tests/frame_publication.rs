//! Publication order through the production typed frame driver, without a window.
#![forbid(unsafe_code)]
#[path = "support/battle_context.rs"]
mod battle_context;
use std::cell::RefCell;
use uqm_engine::observe::{CheckpointView, Injected, InputView, Io, Observer, Presented};
use uqm_modes::input::frame::PresentationBoundary;

thread_local! { static EVENTS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) }; }
fn event(value: &'static str) {
    EVENTS.with_borrow_mut(|events| events.push(value));
}
fn present(_: &uqm_engine::graphics::renderer::Renderer, boundary: PresentationBoundary) {
    event(match boundary {
        PresentationBoundary::LoopEntry => "entry",
        PresentationBoundary::CallbackComplete => "present",
    });
}
struct Recording(Option<InputView>);
impl Observer for Recording {
    fn input_admitted(&mut self, view: &InputView, _: &mut uqm_engine::battle::Cx<'_>) -> Injected {
        event(match view {
            InputView::BeforeUpdate => "before",
            InputView::AfterUpdate(_) => "after",
            _ => panic!("unexpected admission"),
        });
        Injected {
            stop: self.0 == Some(*view),
            seed: None,
            planet_side: None,
            comm_response: None,
        }
    }
    fn simulation(&mut self, _: &uqm_engine::battle::Cx<'_>, boundary: &str) {
        assert_eq!(boundary, "input-loop");
        event("simulation");
    }
    fn checkpoint(&mut self, view: &CheckpointView<'_>) {
        assert_eq!(*view, CheckpointView::InputSampled(HOOK_SAMPLE));
        event("checkpoint");
    }
    fn presented(&mut self, _: &mut Presented) {
        panic!("this test intercepts publication without installing a window or presentation hook");
    }
}

const HOOK_SAMPLE: u16 = 0x7e57;

#[test]
fn nested_first_and_final_publications_surround_the_complete_callback() {
    EVENTS.with_borrow_mut(Vec::clear);
    battle_context::run_with_presentation(present, |input| {
        input.install_callback(uqm_engine::input::InputFrameHook::new(|emit, _| {
            event("hook");
            emit(CheckpointView::InputSampled(HOOK_SAMPLE));
        }));
        let mut observer = Recording(None);
        let mut io = Io {
            observer: &mut observer,
        };
        battle_context::with(|cx| {
            cx.run_input(&mut io, false, |cx, io| {
                event("outer");
                cx.run_input(io, false, |_, _| {
                    event("inner");
                    false
                });
                event("outer-return");
                false
            })
        });
        input.clear_callback();
    });
    EVENTS.with_borrow(|events| {
        assert_eq!(
            *events,
            [
                "entry",
                "before",
                "after",
                "hook",
                "checkpoint",
                "outer",
                "entry",
                "before",
                "after",
                "hook",
                "checkpoint",
                "inner",
                "present",
                "simulation",
                "outer-return",
                "present",
                "simulation"
            ]
        )
    });
}

#[test]
fn admission_stops_publish_entry_without_a_callback_completion() {
    for (stop, expected) in [
        (InputView::BeforeUpdate, vec!["entry", "before"]),
        (InputView::AfterUpdate(0), vec!["entry", "before", "after"]),
    ] {
        EVENTS.with_borrow_mut(Vec::clear);
        battle_context::run_with_presentation(present, |input| {
            input.install_callback(uqm_engine::input::InputFrameHook::new(|_, _| {
                panic!("stopped hook")
            }));
            let mut observer = Recording(Some(stop));
            let mut io = Io {
                observer: &mut observer,
            };
            battle_context::with(|cx| cx.run_input(&mut io, false, |_, _| panic!("stopped frame")));
            input.clear_callback();
        });
        EVENTS.with_borrow(|events| assert_eq!(*events, expected));
    }
}
