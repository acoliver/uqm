//! First-terminal publication and propagation to the game loop.

use super::*;

impl AutomationObserver {
    /// Publish the first terminal outcome and request an activity-loop abort.
    pub(super) fn set_terminal(&self, inner: &mut CoordInner, class: TerminalClass) {
        let class = self.runtime.mirror.terminal.load().unwrap_or(class);
        if !record_first_terminal(&mut inner.terminal_class, class) {
            return;
        }
        inner.replay_final_activity = self.activity.raise_flags(0x4000);
        self.runtime.mirror.terminal.try_set(class);
    }
}
