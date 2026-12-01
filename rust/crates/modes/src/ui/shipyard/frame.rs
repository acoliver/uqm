//! The shipyard hook retains its drawing until registration is removed.

use uqm_engine::input::{InputFrameHook, InputSession};

pub(super) fn install(input: &InputSession, draw: impl Fn() + 'static) {
    input.install_callback(InputFrameHook::new(move |_, _| draw()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    #[serial_test::serial]
    fn suspended_shipyard_hook_retains_its_drawing_until_removed() {
        let input = InputSession::default();
        let draws = Rc::new(Cell::new(0));
        let retained = Rc::downgrade(&draws);
        install(&input, move || draws.set(draws.get() + 1));
        input.callback().unwrap().call(&mut |_| {}, &input);
        assert_eq!(retained.upgrade().unwrap().get(), 1);
        {
            let _suspended = input.scoped_callback(None);
            assert!(input.callback().is_none());
        }
        input.callback().unwrap().call(&mut |_| {}, &input);
        assert_eq!(retained.upgrade().unwrap().get(), 2);
        input.clear_callback();
        assert!(retained.upgrade().is_none());
    }
}
