//! Callback loans cannot outlive the synchronous exploration scope that owns them.

use uqm_engine::input::{InputFrameHook, InputSession};

pub(super) struct CallbackScope<'a> {
    input: &'a InputSession,
    previous: Option<InputFrameHook>,
}

impl<'a> CallbackScope<'a> {
    pub fn suspend(input: &'a InputSession) -> Self {
        Self {
            input,
            previous: input.replace_callback(None),
        }
    }

    pub fn install(input: &'a InputSession, callback: InputFrameHook) -> Self {
        Self {
            input,
            previous: input.replace_callback(Some(callback)),
        }
    }
}

impl Drop for CallbackScope<'_> {
    fn drop(&mut self) {
        self.input.replace_callback(None);
        self.input.replace_callback(self.previous.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn interrupted_nested_trip_restores_only_its_resident_input_owner() {
        let parent = InputSession::default();
        let independent = InputSession::default();
        let calls = Rc::new(Cell::new(0));
        let invoked = calls.clone();
        let orbit = CallbackScope::install(
            &parent,
            InputFrameHook::new(move |_, _| invoked.set(invoked.get() + 1)),
        );
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _trip = CallbackScope::suspend(&parent);
            assert!(parent.callback().is_none());
            let _nested = CallbackScope::suspend(&parent);
            panic!("interrupted nested report");
        }))
        .is_err());
        parent
            .callback()
            .unwrap()
            .call(&mut |_| {}, parent.controls());
        assert_eq!(calls.get(), 1);
        assert!(independent.callback().is_none());
        drop(orbit);
        assert!(parent.callback().is_none());
    }

    #[test]
    fn return_abort_and_encounter_leave_the_underlying_owner_intact() {
        for outcome in ["returned", "aborted", "encounter"] {
            let input = InputSession::default();
            let calls = Rc::new(Cell::new(0));
            let invoked = calls.clone();
            input.replace_callback(Some(InputFrameHook::new(move |_, _| {
                invoked.set(invoked.get() + 1)
            })));
            let run = || {
                let _trip = CallbackScope::suspend(&input);
                assert!(input.callback().is_none());
                outcome
            };
            assert_eq!(run(), outcome);
            input
                .callback()
                .unwrap()
                .call(&mut |_| {}, input.controls());
            assert_eq!(calls.get(), 1);
        }
    }
}
