//! First-terminal outcome classification and wire vocabulary.

use serde::{Deserialize, Serialize};

// ===========================================================================
//  Terminal outcome classification (REQ-STATE-001)
// ===========================================================================

/// The class of a terminal outcome. First-wins: once a terminal class is
/// stored, later errors are secondary and never replace the first outcome.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION.P04
/// @requirement REQ-STATE-001
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TerminalClass {
    /// Scheduler completed all steps successfully.
    Success = 0,
    /// Watchdog input timeout.
    InputTimeout = 1,
    /// Watchdog presentation timeout.
    PresentationTimeout = 2,
    /// Watchdog wall-clock timeout.
    WallTimeout = 3,
    /// Clock regression detected.
    ClockRegression = 4,
    /// Counter overflow.
    CounterOverflow = 5,
    /// Capture generation mismatch (stale/duplicate/zero/future).
    CaptureMismatch = 6,
    /// Semantic assertion mismatch.
    SemanticMismatch = 7,
    /// Trace/file sink failure.
    TraceFailure = 8,
    /// State version overflow.
    StateVersionOverflow = 9,
    /// Capture generation overflow.
    CaptureGenerationOverflow = 10,
    /// Panic in an ABI shell (converted to terminal fallback).
    PanicFallback = 11,
    /// Poisoned runtime mutex.
    PoisonedMutex = 12,
    /// Cooperative stop requested (clean shutdown, not a hard hang).
    CooperativeStop = 13,
    /// Readiness was never reached within the startup budget.
    StartupTimeout = 14,
    /// A ready run stopped making progress within the idle budget.
    IdleTimeout = 15,
}

impl TerminalClass {
    /// Whether this terminal class permits a successful process status.
    #[must_use]
    pub fn is_success(self) -> bool {
        matches!(self, Self::Success | Self::CooperativeStop)
    }
}
