//! Owned page snapshots copied while the track list is locked.

use super::SoundChunk;
use crate::sound::session::state as session;

/// Identity of a cached subtitle page, independent of its displayed bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtitleIdentity(usize);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleSnapshot {
    pub identity: SubtitleIdentity,
    pub text: std::ffi::CString,
}

impl SoundChunk {
    fn subtitle_snapshot(&mut self) -> Option<SubtitleSnapshot> {
        self.ensure_text_cstr();
        self.text_cstr.as_ref().map(|text| SubtitleSnapshot {
            identity: SubtitleIdentity(text.as_ptr() as usize),
            text: text.clone(),
        })
    }
}

/// Copy the current page without lending a pointer beyond the track lock.
pub fn subtitle_snapshot() -> Option<SubtitleSnapshot> {
    let mut state = session().track.lock_arc();
    let current = state.cur_sub_chunk?;
    state.chunks[current].subtitle_snapshot()
}

/// Copy history in the native traversal order: the head, then tagged successor pages.
pub fn subtitle_history() -> Vec<SubtitleSnapshot> {
    let mut state = session().track.lock_arc();
    state
        .chunks
        .iter_mut()
        .enumerate()
        .filter(|(index, chunk)| *index == 0 || chunk.tag_me)
        .filter_map(|(_, chunk)| chunk.subtitle_snapshot())
        .collect()
}
