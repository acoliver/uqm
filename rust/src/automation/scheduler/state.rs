use super::*;

impl SchedulerState {
    pub(in crate::automation) fn requested_capture(&self) -> CaptureGeneration {
        match self.phase {
            ActionPhase::WaitingCapture { generation } => generation,
            _ => CaptureGeneration(0),
        }
    }

    /// `true` if this state is terminal (absorbing).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        self.terminal.is_some()
    }

    /// Initial state at step 0, waiting for input.
    #[must_use]
    pub const fn initial() -> Self {
        Self {
            step_index: 0,
            phase: ActionPhase::WaitingForInput,
            state_version: 0,
            capture_generation: CaptureGeneration(0),
            terminal: None,
        }
    }
}
