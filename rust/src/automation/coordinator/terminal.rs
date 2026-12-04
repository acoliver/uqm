//! First-terminal publication and propagation to the game loop.

use super::*;
use crate::automation::runtime::{Callback, Terminal};

impl AutomationObserver {
    pub(crate) fn enter_callback(&self) -> Option<Callback<'_>> {
        self.run.enter()
    }

    pub(crate) fn terminal_class(&self) -> Option<TerminalClass> {
        self.run.terminal.get().map(|terminal| terminal.class)
    }

    pub(super) fn set_terminal(&self, class: TerminalClass) {
        self.run.terminal.get_or_init(|| Terminal {
            class,
            activity: self.activity.raise_flags(0x4000),
        });
    }

    // The admission guard serializes other callers. A busy cursor here is a
    // callback on this thread during a run-owned effect, not another tick.
    pub(crate) fn in_transaction(&self) -> bool {
        self.inner.try_lock().is_none()
    }

    pub(super) fn transaction(&self) -> Option<parking_lot::MutexGuard<'_, CoordInner>> {
        let inner = self.inner.try_lock();
        if inner.is_none() {
            self.reject_reentry();
        }
        inner
    }

    pub(crate) fn reject_reentry(&self) {
        self.set_terminal(TerminalClass::SemanticMismatch);
    }
}
