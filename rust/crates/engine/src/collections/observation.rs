//! One run's ordered observation log: element, hook, image and resource
//! events and save witnesses, for the parity journal and fixture proofs.
//!
//! A [`Sink`] is owned by the run that reads it and lent to the owners that
//! record (the game kernel and the graphics session). Owners without one
//! build no event.

use std::sync::Arc;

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
        callback: &'static str,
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

/// An optional handle to one run's log; clones share the same log.
#[derive(Clone, Debug, Default)]
pub struct Sink(Option<Arc<parking_lot::Mutex<Log>>>);

#[derive(Debug, Default)]
struct Log {
    events: Vec<Event>,
    saves: Vec<(u16, bool)>,
}

impl Sink {
    /// A new, empty log that records.
    #[must_use]
    pub fn recording() -> Self {
        Self(Some(Arc::default()))
    }

    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.0.is_some()
    }

    /// Record an event; it is built only while this sink records.
    pub fn record(&self, event: impl FnOnce() -> Event) {
        if let Some(log) = &self.0 {
            let event = event();
            log.lock().events.push(event);
        }
    }

    /// A hook call; `parent` is the journal key of its owner.
    pub fn observe(&self, callback: &'static str, parent: Option<SlotKey>) {
        self.record(|| Event::Hook { parent, callback });
    }

    pub fn observe_views<T>(&self, frames: &[T], role: &str, address: impl Fn(&T) -> usize) {
        self.record(|| Event::FrameSet {
            address: frames.as_ptr() as usize,
            frames: frames.iter().map(address).collect(),
            role: role.into(),
        });
    }

    /// Move a global view into the ambient slot and the ambient frame into
    /// the view; both assignments are observed even when the frame does not
    /// change.
    pub fn swap_image_view(
        &self,
        ambient: &mut crate::graphics::drawable::FrameId,
        view: &mut crate::graphics::drawable::FrameId,
    ) {
        let previous = *ambient;
        self.assign_frame(ambient, *view, false);
        self.assign_frame(view, previous, true);
    }

    fn assign_frame(
        &self,
        slot: &mut crate::graphics::drawable::FrameId,
        frame: crate::graphics::drawable::FrameId,
        source_view: bool,
    ) {
        self.record(|| Event::ImageFrame {
            slot: std::ptr::from_mut(slot) as usize,
            address: frame.bits(),
            source_view,
        });
        *slot = frame;
    }

    pub fn record_save(&self, slot: u16, loading: bool) {
        if let Some(log) = &self.0 {
            log.lock().saves.push((slot, loading));
        }
    }

    pub fn take_saves(&self) -> Vec<(u16, bool)> {
        self.0
            .as_ref()
            .map_or_else(Vec::new, |log| std::mem::take(&mut log.lock().saves))
    }

    pub fn inspect_pending<R>(&self, read: impl FnOnce(&[Event]) -> R) -> R {
        match &self.0 {
            Some(log) => read(&log.lock().events),
            None => read(&[]),
        }
    }

    pub fn drain(&self) -> Vec<Event> {
        self.0
            .as_ref()
            .map_or_else(Vec::new, |log| std::mem::take(&mut log.lock().events))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::drawable::FrameId;

    #[test]
    fn swapping_views_observes_both_assignments_and_exchanges_the_frames() {
        let trace = Sink::recording();
        let mut ambient = FrameId::fixture(1 << 16);
        let mut view = FrameId::fixture(2 << 16);
        let (ambient_slot, view_slot) = (
            std::ptr::from_ref(&ambient) as usize,
            std::ptr::from_ref(&view) as usize,
        );
        trace.swap_image_view(&mut ambient, &mut view);
        assert_eq!((ambient.bits(), view.bits()), (2 << 16, 1 << 16));
        let events = trace.drain();
        assert!(matches!(
            events.as_slice(),
            [
                Event::ImageFrame { slot: a, address: 0x2_0000, source_view: false },
                Event::ImageFrame { slot: v, address: 0x1_0000, source_view: true },
            ] if *a == ambient_slot && *v == view_slot
        ));
    }

    #[test]
    fn an_absent_sink_builds_no_event_and_stores_nothing() {
        let trace = Sink::default();
        assert!(!trace.is_recording());
        trace.record(|| panic!("a disabled sink built an event"));
        trace.record_save(3, true);
        assert!(trace.drain().is_empty());
        assert!(trace.take_saves().is_empty());
        assert_eq!(trace.inspect_pending(<[_]>::len), 0);
        let mut ambient = FrameId::fixture(1 << 16);
        let mut view = FrameId::fixture(2 << 16);
        trace.swap_image_view(&mut ambient, &mut view);
        assert_eq!((ambient.bits(), view.bits()), (2 << 16, 1 << 16));
    }

    #[test]
    fn clones_share_one_ordered_log_and_separate_runs_do_not() {
        let run = Sink::recording();
        let lent = run.clone();
        let other = Sink::recording();
        run.record(|| Event::ResetPool);
        lent.record(|| Event::SpaceActive(true));
        other.record(|| Event::SpaceActive(false));
        lent.observe("test_hook", None);
        lent.observe_views(&[1_usize, 2], "role", |value| *value * 16);
        lent.record_save(4, false);
        run.record_save(5, true);
        assert_eq!(run.inspect_pending(<[_]>::len), 4);
        let events = run.drain();
        assert!(matches!(
            events.as_slice(),
            [
                Event::ResetPool,
                Event::SpaceActive(true),
                Event::Hook { parent: None, callback: "test_hook" },
                Event::FrameSet { frames, role, .. },
            ] if frames == &[16, 32] && role == "role"
        ));
        assert!(lent.drain().is_empty());
        assert_eq!(lent.take_saves(), [(4, false), (5, true)]);
        assert!(run.take_saves().is_empty());
        assert!(matches!(
            other.drain().as_slice(),
            [Event::SpaceActive(false)]
        ));
    }
}
