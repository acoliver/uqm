//! Battle checkpoints one run observed: progress shared with the migration
//! trace, counted from the battle loop's reset and advance checkpoints and
//! from fixture redraws, and flagship loss.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct BattleObservation {
    pub frames: BattleFrames,
    pub flagship_destroyed: AtomicBool,
}

/// Battle frames since the last battle reset.
#[derive(Debug, Default)]
pub struct BattleFrames(AtomicU64);

impl BattleFrames {
    pub fn reset(&self) {
        self.0.store(0, Ordering::Release);
    }

    pub fn advance(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }

    #[must_use]
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    /// Typed assertion that the battle has progressed at least `min_frames`.
    pub fn assert_progress(&self, min_frames: u64) -> Result<u64, String> {
        let actual = self.current();
        if actual >= min_frames {
            Ok(actual)
        } else {
            Err(format!(
                "battle frame assertion failed: expected >= {min_frames}, got {actual}"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_start_at_zero_and_advance_monotonically_until_reset() {
        let frames = BattleFrames::default();
        assert_eq!(frames.current(), 0);
        for _ in 0..3 {
            frames.advance();
        }
        assert_eq!(frames.current(), 3);
        frames.reset();
        assert_eq!(frames.current(), 0);
    }

    #[test]
    fn separate_runs_count_separately() {
        let (first, second) = (BattleFrames::default(), BattleFrames::default());
        first.advance();
        assert_eq!((first.current(), second.current()), (1, 0));
    }

    #[test]
    fn progress_assertion_reports_the_shortfall() {
        let frames = BattleFrames::default();
        for _ in 0..20 {
            frames.advance();
        }
        assert_eq!(frames.assert_progress(20), Ok(20));
        assert_eq!(frames.assert_progress(15), Ok(20));
        let error = frames.assert_progress(21).unwrap_err();
        assert!(error.contains("expected >= 21"));
        assert!(error.contains("got 20"));
    }
}
