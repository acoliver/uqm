//! The typed driver exercises the same nested native input and completion loop.
#![forbid(unsafe_code)]
#[path = "support/battle_context.rs"]
mod battle_context;

use std::{cell::RefCell, rc::Rc};
use uqm_engine::observe::{
    CampaignView, CheckpointView, Injected, InputView, Io, Observer, Presented,
};

struct Recording {
    events: Rc<RefCell<Vec<&'static str>>>,
    activities: Rc<RefCell<Vec<u16>>>,
    stop: Option<InputView>,
}

impl Observer for Recording {
    fn input_admitted(
        &mut self,
        view: &InputView,
        cx: &mut uqm_engine::battle::Cx<'_>,
    ) -> Injected {
        let campaign = CampaignView::for_input(*view, || CampaignView::capture(cx));
        match view {
            InputView::BeforeUpdate => {
                assert!(
                    campaign.is_some(),
                    "admission receives an owned campaign view"
                );
                self.events.borrow_mut().push("before");
            }
            InputView::AfterUpdate(activity) => {
                self.activities.borrow_mut().push(*activity);
                assert!(
                    campaign.is_none(),
                    "post-update does not capture the campaign"
                );
                self.events.borrow_mut().push("after");
            }
            InputView::Active => {
                assert!(campaign.is_none());
                self.events.borrow_mut().push("hook");
            }
            _ => panic!("unexpected input boundary {view:?}"),
        }
        Injected {
            stop: self.stop == Some(*view),
            seed: None,
            planet_side: None,
            comm_response: None,
        }
    }

    fn simulation(&mut self, _: &uqm_engine::battle::Cx<'_>, boundary: &str) {
        assert_eq!(boundary, "input-loop");
        self.events.borrow_mut().push("complete");
    }

    fn checkpoint(&mut self, view: &CheckpointView<'_>) {
        assert_eq!(*view, CheckpointView::InputSampled(HOOK_SAMPLE));
        self.events.borrow_mut().push("hook");
    }

    fn presented(&mut self, _: &mut Presented) {
        panic!("this test does not install a window or presentation hook");
    }
}

fn record_hook(emit: &mut dyn FnMut(CheckpointView<'_>), input: &uqm_engine::input::InputControls) {
    assert_eq!(input.menu_sounds(), (32, 64));
    emit(CheckpointView::InputSampled(HOOK_SAMPLE));
}

/// The sample the installed input hook reports, distinct from any test activity.
const HOOK_SAMPLE: u16 = 0x7e57;

#[test]
fn nested_callbacks_complete_before_the_outer_frame_and_stopped_admission_does_not_update() {
    battle_context::run(|input| {
        uqm_engine::graphics::state::init_headless(Default::default());
        input.set_default_menu_repeat(uqm_engine::time::counter_abi::get_time_counter());
        input.set_menu_sounds(32, 64);
        uqm_rust::mainloop::input_abi::set_input_callback(
            input,
            Some(uqm_engine::input::InputFrameHook::new(record_hook)),
        );
        let events = Rc::new(RefCell::new(Vec::new()));
        let activities = Rc::new(RefCell::new(Vec::new()));
        let mut observer = Recording {
            events: events.clone(),
            activities: activities.clone(),
            stop: None,
        };
        let mut io = Io {
            observer: &mut observer,
        };
        crate::battle_context::with(|cx| {
            cx.world.set_activity(0);
            cx.run_input(&mut io, true, |cx, io| {
                events.borrow_mut().push("outer");
                cx.world.set_activity(1);
                cx.run_input(io, false, |cx, _| {
                    assert_eq!(cx.world.activity(), 1);
                    cx.world.set_activity(2);
                    events.borrow_mut().push("nested");
                    false
                });
                assert_eq!(cx.world.activity(), 2);
                false
            });
        });
        assert_eq!(
            *events.borrow(),
            [
                "before", "after", "hook", "outer", "before", "after", "hook", "nested",
                "complete", "complete"
            ]
        );
        assert_eq!(*activities.borrow(), [0, 1]);
        observer.stop = Some(InputView::BeforeUpdate);
        events.borrow_mut().clear();
        let select = uqm_engine::input::frames::KEY_MENU_SELECT as usize;
        input.set_menu_key(select, true);
        assert_eq!(input.immediate().menu[select], 1);
        assert_eq!(input.current().menu[select], 0);
        assert_eq!(input.pulsed().menu[select], 0);
        let mut frame = AdmittedFrame {
            events: events.clone(),
            admissions: 0,
        };
        let mut io = Io {
            observer: &mut observer,
        };
        crate::battle_context::with(|cx| {
            cx.run_input_frame(&mut io, false, &mut frame);
        });
        assert_eq!(*events.borrow(), ["mode-before", "before"]);
        assert_eq!(frame.admissions, 1);
        assert_eq!(*activities.borrow(), [0, 1]);
        assert_eq!(input.immediate().menu[select], 1);
        assert_eq!(input.current().menu[select], 0);
        assert_eq!(input.pulsed().menu[select], 0);
        uqm_rust::mainloop::input_abi::set_input_callback(input, None);
        uqm_engine::graphics::state::uninit_headless();
    });
}

struct AdmittedFrame {
    events: Rc<RefCell<Vec<&'static str>>>,
    admissions: usize,
}

impl uqm_engine::input::Frame for AdmittedFrame {
    fn admit(
        &mut self,
        cx: &mut uqm_engine::battle::Cx<'_>,
        io: &mut Io<'_>,
        view: InputView,
    ) -> Injected {
        self.events.borrow_mut().push(match view {
            InputView::BeforeUpdate => "mode-before",
            InputView::AfterUpdate(_) => "mode-after",
            _ => panic!("unexpected mode admission {view:?}"),
        });
        self.admissions += 1;
        uqm_engine::input::admit_observer(cx, io, view)
    }

    fn frame(&mut self, _: &mut uqm_engine::battle::Cx<'_>, _: &mut Io<'_>) -> bool {
        assert_eq!(self.admissions, 2);
        self.events.borrow_mut().push("mode-frame");
        false
    }
}

#[test]
fn mode_owned_frame_admission_keeps_the_native_observer_order() {
    battle_context::run(|input| {
        uqm_engine::graphics::state::init_headless(Default::default());
        input.set_default_menu_repeat(uqm_engine::time::counter_abi::get_time_counter());
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut observer = Recording {
            events: events.clone(),
            activities: Default::default(),
            stop: None,
        };
        let mut frame = AdmittedFrame {
            events: events.clone(),
            admissions: 0,
        };
        crate::battle_context::with(|cx| {
            cx.run_input_frame(
                &mut Io {
                    observer: &mut observer,
                },
                false,
                &mut frame,
            );
        });
        assert_eq!(
            *events.borrow(),
            [
                "mode-before",
                "before",
                "mode-after",
                "after",
                "mode-frame",
                "complete"
            ]
        );
        uqm_engine::graphics::state::uninit_headless();
    });
}

#[test]
fn post_update_stop_keeps_sampled_input_but_skips_hook_frame_and_completion() {
    battle_context::run(|input| {
        use uqm_engine::input::frames::KEY_MENU_SELECT;

        uqm_engine::graphics::state::init_headless(Default::default());
        input.set_default_menu_repeat(uqm_engine::time::counter_abi::get_time_counter());
        input.set_menu_sounds(32, 64);
        uqm_rust::mainloop::input_abi::set_input_callback(
            input,
            Some(uqm_engine::input::InputFrameHook::new(record_hook)),
        );
        struct SampledFrame;

        impl uqm_engine::input::Frame for SampledFrame {
            fn admit(
                &mut self,
                cx: &mut uqm_engine::battle::Cx<'_>,
                io: &mut Io<'_>,
                view: InputView,
            ) -> Injected {
                let expected = match view {
                    InputView::BeforeUpdate => 0,
                    InputView::AfterUpdate(_) => 1,
                    _ => panic!("unexpected admission {view:?}"),
                };
                let controls = cx.kernel.input_controls();
                let select = KEY_MENU_SELECT as usize;
                assert_eq!(controls.current().menu[select], expected);
                assert_eq!(controls.pulsed().menu[select], expected);
                uqm_engine::input::admit_observer(cx, io, view)
            }

            fn frame(&mut self, _: &mut uqm_engine::battle::Cx<'_>, _: &mut Io<'_>) -> bool {
                panic!("post-update stop invoked the mode frame");
            }
        }

        let select = KEY_MENU_SELECT as usize;
        input.set_menu_key(select, true);
        assert_eq!(input.immediate().menu[select], 1);
        assert_eq!(input.current().menu[select], 0);
        assert_eq!(input.pulsed().menu[select], 0);
        let events = Rc::new(RefCell::new(Vec::new()));
        let activities = Rc::new(RefCell::new(Vec::new()));
        let mut observer = Recording {
            events: events.clone(),
            activities: activities.clone(),
            stop: Some(InputView::AfterUpdate(0)),
        };
        battle_context::with(|cx| {
            cx.world.set_activity(0);
            cx.run_input_frame(
                &mut Io {
                    observer: &mut observer,
                },
                false,
                &mut SampledFrame,
            );
        });
        assert_eq!(*events.borrow(), ["before", "after"]);
        assert_eq!(*activities.borrow(), [0]);
        assert_eq!(input.current().menu[select], 1);
        assert_eq!(input.pulsed().menu[select], 1);
        uqm_rust::mainloop::input_abi::set_input_callback(input, None);
        uqm_engine::graphics::state::uninit_headless();
    });
}
