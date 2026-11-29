//! Narrow monotonic read-only battle-frame observer for S3 semantic proof.
//!
//! This module provides a typed, bounds-safe battle-frame counter that can be
//! incremented from C code via FFI and observed/asserted from Rust tests.
//! It is a read-only observation hook — it does not modify battle logic.
//!
//! @plan PLAN-20260723-RUNTIME-AUTOMATION S3 (authorized cross-domain correction #12)

use portable_atomic::AtomicU64;
use std::sync::atomic::Ordering;

/// Global monotonic battle-frame counter.
///
/// Incremented by `rust_battle_frame_advance()` from the C battle loop.
/// Read by Rust automation/proof code to assert battle progress.
struct Observation {
    frames: AtomicU64,
    enabled: std::sync::atomic::AtomicBool,
    events: parking_lot::Mutex<Vec<Event>>,
    saves: parking_lot::Mutex<Vec<(u16, bool)>>,
}
static BATTLE_FRAME_COUNT: Observation = Observation {
    frames: AtomicU64::new(0),
    enabled: std::sync::atomic::AtomicBool::new(false),
    events: parking_lot::Mutex::new(Vec::new()),
    saves: parking_lot::Mutex::new(Vec::new()),
};
pub use super::pool::SlotKey;

#[derive(Debug)]
pub enum Event {
    /// An element was allocated; `None` when its table was full.
    Allocate(Option<SlotKey>),
    Free(SlotKey),
    ResetPool,
    SpaceActive(bool),
    DrawableFree(usize),
    ResourcesFree {
        descriptor: usize,
        icons: bool,
        battle: bool,
    },
    Drawable(usize),
    Frame {
        address: usize,
        owner: usize,
        index: u16,
    },
    FrameSet {
        address: usize,
        frames: Vec<usize>,
        role: String,
    },
    /// A frame stored in engine-global storage or in a frame array's view.
    ImageFrame {
        slot: usize,
        address: usize,
        source_view: bool,
    },
    ElementFrame {
        element: SlotKey,
        image: ElementImage,
        frame: usize,
    },
    ElementSet {
        element: SlotKey,
        image: ElementImage,
        frames: usize,
        single: Option<usize>,
    },
    /// Image bindings follow a copy of image fields between elements.
    ElementCopy {
        target: SlotKey,
        source: SlotKey,
        images: ImageCopy,
    },
    Spawn {
        ship: SlotKey,
        side: i16,
        species: u32,
    },
    Hook {
        parent: Option<SlotKey>,
        callback: usize,
    },
}

/// The image fields of an element record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementImage {
    CurrentFrame,
    CurrentFrames,
    NextFrame,
    NextFrames,
    IntersectFrame,
}

/// Which image fields a record copy carries, as (source, target) pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageCopy {
    CurrentToNext,
    NextToCurrent,
    NextFramesToCurrent,
    Whole,
}
impl ImageCopy {
    pub fn pairs(self) -> &'static [(ElementImage, ElementImage)] {
        use ElementImage::*;
        match self {
            Self::CurrentToNext => &[(CurrentFrame, NextFrame), (CurrentFrames, NextFrames)],
            Self::NextToCurrent => &[(NextFrame, CurrentFrame), (NextFrames, CurrentFrames)],
            Self::NextFramesToCurrent => &[(NextFrames, CurrentFrames)],
            Self::Whole => &[
                (CurrentFrame, CurrentFrame),
                (CurrentFrames, CurrentFrames),
                (NextFrame, NextFrame),
                (NextFrames, NextFrames),
                (IntersectFrame, IntersectFrame),
            ],
        }
    }
}

pub fn observe_views<T>(frames: &[T], role: &str, address: impl Fn(&T) -> usize) {
    record(|| Event::FrameSet {
        address: frames.as_ptr() as usize,
        frames: frames.iter().map(address).collect(),
        role: role.into(),
    });
}

pub fn enable() {
    BATTLE_FRAME_COUNT.enabled.store(true, Ordering::Release);
}
/// Record an event; it is built only while observation is enabled.
pub fn record(event: impl FnOnce() -> Event) {
    if BATTLE_FRAME_COUNT.enabled.load(Ordering::Acquire) {
        BATTLE_FRAME_COUNT.events.lock().push(event());
    }
}
pub fn observe(callback: usize, parent: Option<SlotKey>) {
    record(|| Event::Hook { parent, callback });
}
pub fn record_save(slot: u16, loading: bool) {
    if BATTLE_FRAME_COUNT.enabled.load(Ordering::Acquire) {
        BATTLE_FRAME_COUNT.saves.lock().push((slot, loading));
    }
}
pub fn take_saves() -> Vec<(u16, bool)> {
    std::mem::take(&mut *BATTLE_FRAME_COUNT.saves.lock())
}
pub fn inspect_pending<R>(read: impl FnOnce(&[Event]) -> R) -> R {
    read(&BATTLE_FRAME_COUNT.events.lock())
}
pub fn drain() -> Vec<Event> {
    std::mem::take(&mut *BATTLE_FRAME_COUNT.events.lock())
}

/// Reset the battle-frame counter to zero.
///
/// Called at the start of a battle. Safe to call multiple times.
///
/// # Safety
///
/// This function is safe to call from C.
pub fn reset() {
    BATTLE_FRAME_COUNT.frames.store(0, Ordering::Release);
}

/// Move a global view into the ambient slot and the ambient frame into the
/// view; both assignments are observed even when the frame does not change.
pub fn swap_image_view(
    ambient: &mut crate::graphics::drawable::FrameId,
    view: &mut crate::graphics::drawable::FrameId,
) {
    let previous = *ambient;
    assign_frame(ambient, *view, false);
    assign_frame(view, previous, true);
}

fn assign_frame(
    slot: &mut crate::graphics::drawable::FrameId,
    frame: crate::graphics::drawable::FrameId,
    source_view: bool,
) {
    record(|| Event::ImageFrame {
        slot: std::ptr::from_mut(slot) as usize,
        address: frame.bits(),
        source_view,
    });
    *slot = frame;
}

/// Advance the battle-frame counter by one.
///
/// Called from the stable frame seam in the C battle loop.
/// This is a monotonic counter — it only goes up until reset.
///
/// # Safety
///
/// This function is safe to call from C.
pub fn advance() {
    BATTLE_FRAME_COUNT.frames.fetch_add(1, Ordering::AcqRel);
}

/// Read the current battle-frame count.
///
/// Returns the monotonic frame count since the last reset.
#[must_use]
pub fn current_frame() -> u64 {
    BATTLE_FRAME_COUNT.frames.load(Ordering::Acquire)
}

/// Typed assertion that the battle has progressed at least `min_frames`.
///
/// Returns `Ok(())` if the frame count is >= `min_frames`, or an error
/// message describing the shortfall.
///
/// @plan PLAN-20260723-RUNTIME-AUTOMATION S3
pub fn assert_progress(min_frames: u64) -> Result<u64, String> {
    let actual = current_frame();
    if actual >= min_frames {
        Ok(actual)
    } else {
        Err(format!(
            "battle frame assertion failed: expected >= {min_frames}, got {actual}"
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[serial]
    fn swapping_views_observes_both_assignments_and_exchanges_the_frames() {
        use crate::graphics::drawable::FrameId;
        enable();
        drain();
        let mut ambient = FrameId::from_bits(1 << 16);
        let mut view = FrameId::from_bits(2 << 16);
        let (ambient_slot, view_slot) = (
            std::ptr::from_ref(&ambient) as usize,
            std::ptr::from_ref(&view) as usize,
        );
        swap_image_view(&mut ambient, &mut view);
        assert_eq!((ambient.bits(), view.bits()), (2 << 16, 1 << 16));
        let events = drain();
        assert!(matches!(
            events.as_slice(),
            [
                Event::ImageFrame { slot: a, address: 0x2_0000, source_view: false },
                Event::ImageFrame { slot: v, address: 0x1_0000, source_view: true },
            ] if *a == ambient_slot && *v == view_slot
        ));
    }

    use super::*;
    use serial_test::serial;

    fn reset_for_test() {
        BATTLE_FRAME_COUNT.frames.store(0, Ordering::Release);
    }

    #[test]
    #[serial]
    fn frame_counter_starts_at_zero_after_reset() {
        reset_for_test();
        assert_eq!(current_frame(), 0);
    }

    #[test]
    #[serial]
    fn frame_counter_advances_monotonically() {
        reset_for_test();
        advance();
        advance();
        advance();
        assert_eq!(current_frame(), 3);
    }

    #[test]
    #[serial]
    fn ffi_advance_matches_rust_advance() {
        reset_for_test();
        for _ in 0..10 {
            advance();
        }
        assert_eq!(current_frame(), 10);
    }

    #[test]
    #[serial]
    fn ffi_reset_clears_counter() {
        reset_for_test();
        for _ in 0..5 {
            advance();
        }
        assert_eq!(current_frame(), 5);
        reset();
        assert_eq!(current_frame(), 0);
    }

    #[test]
    #[serial]
    fn assert_progress_succeeds_when_met() {
        reset_for_test();
        for _ in 0..20 {
            advance();
        }
        assert_eq!(assert_progress(20), Ok(20));
        assert_eq!(assert_progress(15), Ok(20));
    }

    #[test]
    #[serial]
    fn assert_progress_fails_with_shortfall() {
        reset_for_test();
        for _ in 0..5 {
            advance();
        }
        let err = assert_progress(10).unwrap_err();
        assert!(err.contains("expected >= 10"));
        assert!(err.contains("got 5"));
    }
}
