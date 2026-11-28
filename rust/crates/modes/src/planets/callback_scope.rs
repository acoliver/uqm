#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};
    use uqm_engine::input::{InputFrameHook, InputSession};

    #[test]
    fn interrupted_nested_trip_restores_only_its_resident_input_owner() {
        let parent = InputSession::default();
        let independent = InputSession::default();
        let calls = Rc::new(Cell::new(0));
        let invoked = calls.clone();
        let orbit = parent.scoped_callback(Some(InputFrameHook::new(move |_, _| {
            invoked.set(invoked.get() + 1)
        })));
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _trip = parent.scoped_callback(None);
            assert!(parent.callback().is_none());
            let _nested = parent.scoped_callback(None);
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
            input.install_callback(hook(100));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _orbit = input.scoped_callback(Some(hook(10)));
                input.callback().unwrap().call(&mut |_| {}, &input);
                {
                    let _trip = input.scoped_callback(None);
                    assert!(input.callback().is_none());
                    {
                        let _report = input.scoped_callback(Some(hook(1)));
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
            input.clear_callback();
            assert!(input.callback().is_none());
        }
    }

    #[test]
    fn return_abort_and_encounter_leave_the_underlying_owner_intact() {
        for outcome in ["returned", "aborted", "encounter"] {
            let input = InputSession::default();
            let calls = Rc::new(Cell::new(0));
            let invoked = calls.clone();
            input.install_callback(InputFrameHook::new(move |_, _| {
                invoked.set(invoked.get() + 1)
            }));
            let run = || {
                let _trip = input.scoped_callback(None);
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
