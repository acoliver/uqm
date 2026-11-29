//! Subtitle notifications carry the stream identity across the unlocked boundary.
use super::{session, SoundSample, TrackPlayerState};
use parking_lot::Mutex;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Weak,
};

pub type TrackCallback = Arc<dyn Fn(i32) + Send + Sync>;

pub(super) struct Tag {
    sample: Weak<Mutex<SoundSample>>,
    index: usize,
    callback: TrackCallback,
}

pub(super) fn queue(state: &mut TrackPlayerState, index: usize) {
    let Some(callback) = state.chunks[index].callback.clone() else {
        state.cur_sub_chunk = Some(index);
        return;
    };
    let sample = state
        .sound_sample
        .as_ref()
        .unwrap_or_else(|| panic!("tagged track has a sample"));
    state.pending_tags.push_back(Tag {
        sample: Arc::downgrade(sample),
        index,
        callback,
    });
}

fn owns_tag(state: &TrackPlayerState, tag: &Tag) -> bool {
    state
        .sound_sample
        .as_ref()
        .is_some_and(|sample| Weak::ptr_eq(&tag.sample, &Arc::downgrade(sample)))
}

struct DispatchGuard<'a> {
    active: &'a AtomicBool,
    armed: bool,
}
impl DispatchGuard<'_> {
    fn release(&mut self) {
        self.armed = false;
        self.active.store(false, Ordering::Release);
    }
}
impl Drop for DispatchGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.active.store(false, Ordering::Release);
        }
    }
}

pub(crate) fn dispatch() {
    let playback = session();
    if playback
        .tags_dispatching
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let mut guard = DispatchGuard {
        active: &playback.tags_dispatching,
        armed: true,
    };
    loop {
        let tag = {
            let mut state = playback.track.lock_arc();
            let Some(tag) = state.pending_tags.pop_front() else {
                // Release admission while the queue is locked, so an emitter cannot miss delivery.
                guard.release();
                return;
            };
            if !owns_tag(&state, &tag) {
                continue;
            }
            tag
        };
        (tag.callback)(0);
        let mut state = playback.track.lock_arc();
        if owns_tag(&state, &tag) {
            state.cur_sub_chunk = Some(tag.index);
        }
    }
}
