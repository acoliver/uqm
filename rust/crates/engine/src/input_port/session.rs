//! Explicit dependencies supplied to synchronous input and widget callbacks.

use super::controls::InputControls;
use crate::configuration::{Configuration, Preferences};
use std::{cell::RefCell, ops::Deref, rc::Rc};

type FrameCallback =
    dyn Fn(&mut dyn FnMut(crate::observe_port::CheckpointView<'_>), &InputControls);

#[derive(Clone)]
pub struct InputFrameHook(Rc<FrameCallback>);

impl InputFrameHook {
    pub fn new(
        callback: impl Fn(&mut dyn FnMut(crate::observe_port::CheckpointView<'_>), &InputControls)
            + 'static,
    ) -> Self {
        Self(Rc::new(callback))
    }

    pub fn call(
        &self,
        checkpoint: &mut dyn FnMut(crate::observe_port::CheckpointView<'_>),
        input: &InputControls,
    ) {
        (self.0)(checkpoint, input);
    }
}

#[derive(Clone, Default)]
pub struct InputSession {
    controls: InputControls,
    pub(crate) pacing_stats: Rc<RefCell<crate::threading::pacing::PacingStats>>,
    pub(super) driver: Rc<RefCell<super::sdl_input::DriverState>>,
    callback: Rc<RefCell<super::hooks::Hooks>>,
    pub configuration: Configuration,
}

impl InputSession {
    pub fn new(controls: InputControls, configuration: Configuration) -> Self {
        Self {
            controls,
            driver: Rc::default(),
            pacing_stats: Rc::default(),
            callback: Rc::default(),
            configuration,
        }
    }

    pub fn callback(&self) -> Option<InputFrameHook> {
        self.callback.borrow().current()
    }
    pub fn install_callback(&self, callback: InputFrameHook) {
        self.callback.borrow_mut().install(callback);
    }
    pub fn clear_callback(&self) {
        self.callback.borrow_mut().clear();
    }
    pub fn scoped_callback(&self, callback: Option<InputFrameHook>) -> super::hooks::CallbackScope {
        super::hooks::CallbackScope::enter(&self.callback, callback)
    }
    pub(super) fn start_callbacks(&self) {
        self.callback.borrow_mut().start();
    }
    pub(super) fn retire_callbacks(&self) {
        self.callback.borrow_mut().retire();
    }

    pub fn assert_live(&self) {
        let state = self.callback.borrow();
        assert!(state.is_live(state.generation()), "input session retired");
    }

    pub fn now(&self) -> crate::time::units::GameTickDeadline {
        self.assert_live();
        crate::time::units::GameTickDeadline(crate::host::now_ticks())
    }

    pub fn character_mode(&self) -> CharacterMode {
        self.assert_live();
        self.enter_character_mode();
        CharacterMode {
            input: self.clone(),
            generation: self.callback.borrow().generation(),
        }
    }

    pub fn controls(&self) -> &InputControls {
        &self.controls
    }

    pub fn preferences(&self) -> Preferences {
        self.configuration.preferences()
    }
}

#[must_use]
pub struct CharacterMode {
    input: InputSession,
    generation: u64,
}
impl Drop for CharacterMode {
    fn drop(&mut self) {
        if self.input.callback.borrow().is_live(self.generation) {
            self.input.exit_character_mode();
        }
    }
}

impl Deref for InputSession {
    type Target = InputControls;

    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}

impl std::fmt::Debug for InputSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputSession").finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
