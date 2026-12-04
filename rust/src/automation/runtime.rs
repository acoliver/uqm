//! Admission and close ownership for one run.

use std::{cell::Cell, sync::OnceLock};

use parking_lot::{ReentrantMutex, ReentrantMutexGuard};

use super::{outcome::TerminalClass, trace::OrderedCommit};

#[derive(Clone, Copy)]
pub(super) struct Terminal {
    pub(super) class: TerminalClass,
    pub(super) activity: u16,
}

#[derive(Default)]
pub(crate) struct Run {
    gate: ReentrantMutex<Cell<Admission>>,
    pub(super) terminal: OnceLock<Terminal>,
    pub(super) commit: OrderedCommit,
}

#[derive(Clone, Copy, Default)]
enum Admission {
    #[default]
    Open,
    InCallback,
    Closed,
}

pub(crate) struct Callback<'a> {
    gate: ReentrantMutexGuard<'a, Cell<Admission>>,
    outer: bool,
}

impl Run {
    pub(super) fn enter(&self) -> Option<Callback<'_>> {
        let gate = self.gate.lock();
        let outer = match gate.get() {
            Admission::Closed => return None,
            Admission::Open => true,
            Admission::InCallback => false,
        };
        gate.set(Admission::InCallback);
        Some(Callback { gate, outer })
    }

    /// Take close authority before touching any pending effects or writers.
    pub(super) fn close(&self) -> Result<(), String> {
        let gate = self.gate.lock();
        match gate.get() {
            Admission::Closed => Err("automation coordinator finalized more than once".into()),
            Admission::InCallback => Err("cannot finalize automation within a callback".into()),
            Admission::Open => {
                gate.set(Admission::Closed);
                Ok(())
            }
        }
    }
}

impl Drop for Callback<'_> {
    fn drop(&mut self) {
        if self.outer {
            self.gate.set(Admission::Open);
        }
    }
}
