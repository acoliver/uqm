//! Nested hooks remain in their owning session, including while suspended.
use super::session::InputFrameHook;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

pub(super) struct Hooks {
    frames: Vec<Option<InputFrameHook>>,
    generation: u64,
}
impl Default for Hooks {
    fn default() -> Self {
        Self {
            frames: vec![None],
            generation: 0,
        }
    }
}
impl Hooks {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn is_live(&self, generation: u64) -> bool {
        self.generation == generation && !self.frames.is_empty()
    }
    pub fn current(&self) -> Option<InputFrameHook> {
        self.frames.last().and_then(Clone::clone)
    }
    pub fn install(&mut self, hook: InputFrameHook) {
        let slot = self
            .frames
            .last_mut()
            .unwrap_or_else(|| panic!("input session retired"));
        assert!(slot.is_none(), "input callback already installed");
        *slot = Some(hook);
    }
    pub fn clear(&mut self) {
        *self
            .frames
            .last_mut()
            .unwrap_or_else(|| panic!("input session retired")) = None;
    }
    pub fn retire(&mut self) {
        self.frames.clear();
        self.generation += 1;
    }
    pub fn start(&mut self) {
        if self.frames.is_empty() {
            self.frames.push(None);
        }
    }
}

/// Dropping a scope restores only the enclosing live generation of this session.
#[must_use]
pub struct CallbackScope {
    owner: Weak<RefCell<Hooks>>,
    generation: u64,
    depth: usize,
}
impl CallbackScope {
    pub(super) fn enter(owner: &Rc<RefCell<Hooks>>, hook: Option<InputFrameHook>) -> Self {
        let mut state = owner.borrow_mut();
        assert!(!state.frames.is_empty(), "input session retired");
        state.frames.push(hook);
        Self {
            owner: Rc::downgrade(owner),
            generation: state.generation,
            depth: state.frames.len(),
        }
    }
}
impl Drop for CallbackScope {
    fn drop(&mut self) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let mut state = owner.borrow_mut();
        if self.generation != state.generation {
            return;
        }
        assert_eq!(
            self.depth,
            state.frames.len(),
            "input hook scopes must end in stack order"
        );
        state.frames.pop();
    }
}
