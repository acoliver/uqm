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
        let scope = Self::suspend(input);
        input.replace_callback(Some(callback));
        scope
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
    fn nested_installs_restore_each_owner_after_return_error_and_unwind() {
        for outcome in ["returned", "error", "unwind"] {
            let input = InputSession::default();
            let calls = Rc::new(Cell::new(0));
            let hook = |amount| {
                let calls = calls.clone();
                InputFrameHook::new(move |_, _| calls.set(calls.get() + amount))
            };
            input.replace_callback(Some(hook(100)));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _orbit = CallbackScope::install(&input, hook(10));
                input.callback().unwrap().call(&mut |_| {}, &input);
                {
                    let _trip = CallbackScope::suspend(&input);
                    assert!(input.callback().is_none());
                    {
                        let _report = CallbackScope::install(&input, hook(1));
                        input.callback().unwrap().call(&mut |_| {}, &input);
                    }
                    assert!(input.callback().is_none());
                }
                input.callback().unwrap().call(&mut |_| {}, &input);
                assert_eq!(calls.get(), 21);
                match outcome {
                    "error" => Err("fixture failed after debit"),
                    "unwind" => panic!("interrupted orbit"),
                    _ => Ok(()),
                }
            }));
            match outcome {
                "error" => assert_eq!(result.unwrap(), Err("fixture failed after debit")),
                "unwind" => assert!(result.is_err()),
                _ => assert_eq!(result.unwrap(), Ok(())),
            }
            input.callback().unwrap().call(&mut |_| {}, &input);
            assert_eq!(calls.get(), 121);
            drop(input.replace_callback(None));
            assert!(input.callback().is_none());
        }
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
