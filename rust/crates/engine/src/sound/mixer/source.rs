// source.rs - Audio source management

//! Audio source management for the mixer.
//!
//! Sources represent playback instances that can have buffers queued to them.
//! They support playing, pausing, stopping, and gain control.

use super::native::{self, Operation};
use crate::sound::mixer::buffer::mixer_get_buffer;
use crate::sound::mixer::types::*;
use crate::sound::session::state as session;
use parking_lot::Mutex;
use std::sync::Arc;

/// Audio source for playback
#[derive(Debug)]
pub struct MixerSource {
    pub(crate) native: Option<native::NativeSource>,
    /// Magic number for validation (MIXS)
    pub magic: u32,
    /// Whether the source is locked
    pub locked: bool,
    /// Current playback state
    pub state: SourceState,
    /// Whether playback should loop
    pub looping: bool,
    /// Volume gain (adjusted by MIX_GAIN_ADJ)
    pub gain: f32,
    /// Number of queued buffers
    pub queued_count: u32,
    /// Number of processed buffers
    pub processed_count: u32,
    /// Index of first queued buffer
    pub first_queued: Option<usize>,
    /// Index of next buffer to play
    pub next_queued: Option<usize>,
    /// Index of previously played buffer
    pub prev_queued: Option<usize>,
    /// Index of last queued buffer
    pub last_queued: Option<usize>,
    /// Current position in buffer (bytes)
    pub pos: u32,
    /// Fractional part of position
    pub count: u32,
    /// Cached sample for mono->stereo duplication
    pub sample_cache: f32,
    // @plan PLAN-20260225-AUDIO-HEART.P02b
    // @requirement REQ-SFX-POSITION-01
    /// Positional audio X (stored, not used for panning — matches C behavior)
    pub pos_x: f32,
    /// Positional audio Y
    pub pos_y: f32,
    /// Positional audio Z (default -1.0 for non-positional)
    pub pos_z: f32,
}

impl MixerSource {
    /// Create a new uninitialized source
    pub fn new() -> Self {
        MixerSource {
            native: None,
            magic: MIXER_SRC_MAGIC,
            locked: false,
            state: SourceState::Initial,
            looping: false,
            gain: MIX_GAIN_ADJ,
            queued_count: 0,
            processed_count: 0,
            first_queued: None,
            next_queued: None,
            prev_queued: None,
            last_queued: None,
            pos: 0,
            count: 0,
            sample_cache: 0.0,
            pos_x: 0.0,
            pos_y: 0.0,
            pos_z: -1.0,
        }
    }

    /// Validate that this is a valid source
    pub fn is_valid(&self) -> bool {
        self.magic == MIXER_SRC_MAGIC
    }

    /// Check if source is in a valid state for operations
    pub fn check_state(&self) -> Result<(), MixerError> {
        if self.magic != MIXER_SRC_MAGIC {
            return Err(MixerError::InvalidName);
        }
        if self.locked {
            return Err(MixerError::InvalidOperation);
        }
        Ok(())
    }
}

impl Default for MixerSource {
    fn default() -> Self {
        Self::new()
    }
}

/// Generate new source objects
///
/// Returns handles to newly created sources.
pub fn mixer_gen_sources(n: u32) -> Result<Vec<usize>, MixerError> {
    if n == 0 {
        return Ok(Vec::new());
    }

    let mut pool = session().mixer_sources.lock_arc();
    let mut handles = Vec::with_capacity(n as usize);

    for _ in 0..n {
        let source = Arc::new(Mutex::new(MixerSource::new()));
        let index = pool.len();
        pool.push(Some(source));
        handles.push(index);
    }

    Ok(handles)
}

/// Delete source objects
///
/// Stops valid sources, releases their queued buffers, and removes them from the pool.
pub fn mixer_delete_sources(handles: &[usize]) -> Result<(), MixerError> {
    if handles.is_empty() {
        return Ok(());
    }

    let mut pool = session().mixer_sources.lock_arc();

    // First pass: validate all sources can be deleted
    for &handle in handles {
        if handle >= pool.len() {
            return Err(MixerError::InvalidName);
        }

        let source = pool.get(handle).and_then(|s| s.as_ref());
        match source {
            None => return Err(MixerError::InvalidName),
            Some(src) => src.lock().check_state()?,
        }
    }

    // Release queues before dropping their source owner, so samples can retire.
    for &handle in handles {
        let source = pool[handle].as_ref().ok_or(MixerError::InvalidName)?;
        stop_source(&mut source.lock())?;
        pool[handle] = None;
    }

    Ok(())
}

/// Check if a handle is a valid source
pub fn mixer_is_source(handle: usize) -> bool {
    let pool = session().mixer_sources.lock_arc();

    if handle >= pool.len() {
        return false;
    }

    match &pool[handle] {
        None => false,
        Some(src) => src.lock().is_valid(),
    }
}

/// Get a reference to a source by handle
pub fn mixer_get_source(handle: usize) -> Option<Arc<Mutex<MixerSource>>> {
    let pool = session().mixer_sources.lock_arc();

    if handle >= pool.len() {
        return None;
    }

    pool[handle].as_ref().map(Arc::clone)
}

/// Get all sources with their handles (for mixing)
pub fn get_all_sources() -> Vec<(usize, Arc<Mutex<MixerSource>>)> {
    let pool = session().mixer_sources.lock_arc();
    let mut result = Vec::new();

    for (i, slot) in pool.iter().enumerate() {
        if let Some(source) = slot {
            result.push((i, Arc::clone(source)));
        }
    }

    result
}

/// Change looping without interpreting a property number or integer boolean.
pub fn mixer_set_looping(handle: usize, looping: bool) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();
    native::sync(&mut src);
    src.check_state()?;
    src.looping = looping;
    Ok(())
}

/// Replace the source's queue with one buffer, or clear it.
pub fn mixer_set_buffer(handle: usize, buffer: Option<usize>) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();
    native::sync(&mut src);
    src.check_state()?;
    // Unqueue all existing buffers (matches C mixer_Sourcei MIX_BUFFER)
    if src.queued_count > 0 {
        // Reset buffer states back to Filled
        let mut cur = src.first_queued;
        while let Some(bh) = cur {
            if let Some(buffer) = mixer_get_buffer(bh) {
                let mut buf = buffer.lock();
                cur = buf.next;
                buf.next = None;
                if buf.state == BufferState::Queued as u32
                    || buf.state == BufferState::Playing as u32
                {
                    buf.state = BufferState::Filled as u32;
                }
            } else {
                break;
            }
        }
        src.first_queued = None;
        src.next_queued = None;
        src.prev_queued = None;
        src.last_queued = None;
        src.queued_count = 0;
        src.processed_count = 0;
        src.pos = 0;
        src.count = 0;
    }

    if let Some(buf_handle) = buffer {
        let buffer = mixer_get_buffer(buf_handle).ok_or(MixerError::InvalidName)?;
        let mut buf = buffer.lock();
        if buf.state != BufferState::Filled as u32 {
            return Err(MixerError::InvalidOperation);
        }
        buf.state = BufferState::Queued as u32;
        buf.next = None;
        drop(buf);

        src.first_queued = Some(buf_handle);
        src.next_queued = Some(buf_handle);
        src.prev_queued = None;
        src.last_queued = Some(buf_handle);
        src.queued_count = 1;
    }
    native::rewind(&mut src);
    Ok(())
}

/// Set a float property on a source
pub fn mixer_source_f(handle: usize, prop: SourceProp, value: f32) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();

    native::sync(&mut src);
    src.check_state()?;

    match prop {
        SourceProp::Gain => {
            native::gain(&mut src, value * MIX_GAIN_ADJ);
            Ok(())
        }
        SourceProp::PositionX => {
            src.pos_x = value;
            Ok(())
        }
        SourceProp::PositionY => {
            src.pos_y = value;
            Ok(())
        }
        SourceProp::PositionZ => {
            src.pos_z = value;
            Ok(())
        }
        _ => Err(MixerError::InvalidEnum),
    }
}

/// Set 3-component float vector property (e.g., position).
pub fn mixer_source_fv(
    handle: usize,
    _prop: SourceProp,
    values: &[f32; 3],
) -> Result<(), MixerError> {
    mixer_source_f(handle, SourceProp::PositionX, values[0])?;
    mixer_source_f(handle, SourceProp::PositionY, values[1])?;
    mixer_source_f(handle, SourceProp::PositionZ, values[2])?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceStatus {
    pub looping: bool,
    pub state: SourceState,
    pub queued: u32,
    pub processed: u32,
}

pub fn mixer_source_status(handle: usize) -> Result<SourceStatus, MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();
    native::sync(&mut src);
    src.check_state()?;
    Ok(SourceStatus {
        looping: src.looping,
        state: src.state,
        queued: src.queued_count,
        processed: src.processed_count,
    })
}

/// Get a float property from a source
pub fn mixer_get_source_f(handle: usize, prop: SourceProp) -> Result<f32, MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();

    native::sync(&mut src);
    src.check_state()?;

    match prop {
        SourceProp::Gain => Ok(src.gain / MIX_GAIN_ADJ),
        SourceProp::PositionX => Ok(src.pos_x),
        SourceProp::PositionY => Ok(src.pos_y),
        SourceProp::PositionZ => Ok(src.pos_z),
        _ => Err(MixerError::InvalidEnum),
    }
}

/// Start playback on a source
pub fn mixer_source_play(handle: usize) -> Result<(), MixerError> {
    let source = match mixer_get_source(handle) {
        Some(s) => s,
        None => {
            eprintln!("[mixer] source_play: handle {} NOT FOUND in pool", handle);
            return Err(MixerError::InvalidName);
        }
    };
    let mut src = source.lock();

    native::sync(&mut src);
    src.check_state()?;

    if matches!(src.state, SourceState::Initial | SourceState::Stopped)
        && src.first_queued.is_some()
        && src.next_queued.is_none()
    {
        src.pos = 0;
        src.count = 0;
        src.next_queued = src.first_queued;
        src.prev_queued = None;
        native::rewind(&mut src);
    }

    src.state = SourceState::Playing;
    native::command(&mut src, Operation::Play);
    eprintln!(
        "[mixer] source_play: handle={} state=Playing next_queued={:?} first_queued={:?} gain={}",
        handle, src.next_queued, src.first_queued, src.gain
    );

    Ok(())
}

/// Pause playback on a source
pub fn mixer_source_pause(handle: usize) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();

    native::sync(&mut src);
    src.check_state()?;

    src.state = SourceState::Paused;
    native::command(&mut src, Operation::Pause);
    Ok(())
}

/// Stop playback on a source
pub fn mixer_source_stop(handle: usize) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();
    stop_source(&mut src)
}

fn stop_source(src: &mut MixerSource) -> Result<(), MixerError> {
    native::sync(src);
    src.check_state()?;

    // Reset buffer states back to Filled before clearing queue
    // (matches C mixer_SourceUnqueueAll behaviour)
    let mut cur = src.first_queued;
    while let Some(bh) = cur {
        if let Some(buffer) = mixer_get_buffer(bh) {
            let mut buf = buffer.lock();
            cur = buf.next;
            buf.next = None;
            buf.state = BufferState::Filled as u32;
        } else {
            break;
        }
    }

    src.first_queued = None;
    src.next_queued = None;
    src.prev_queued = None;
    src.last_queued = None;
    src.queued_count = 0;
    src.processed_count = 0;
    src.pos = 0;
    src.count = 0;

    src.state = SourceState::Stopped;
    native::clear(src);
    Ok(())
}

/// Rewind a source to the beginning
pub fn mixer_source_rewind(handle: usize) -> Result<(), MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();

    native::sync(&mut src);
    src.check_state()?;

    // Reset processed buffers back to Queued (matches C mixer_SourceRewind_internal)
    let mut cur = src.first_queued;
    while let Some(bh) = cur {
        if let Some(buffer) = mixer_get_buffer(bh) {
            let mut buf = buffer.lock();
            if buf.state != BufferState::Queued as u32 {
                buf.state = BufferState::Queued as u32;
            }
            cur = buf.next;
        } else {
            break;
        }
    }

    src.pos = 0;
    src.count = 0;
    src.processed_count = 0;
    src.next_queued = src.first_queued;
    src.prev_queued = None;
    src.state = SourceState::Initial;
    native::rewind(&mut src);
    Ok(())
}

/// Queue buffers to a source
pub fn mixer_source_queue_buffers(
    handle: usize,
    buffer_handles: &[usize],
) -> Result<(), MixerError> {
    if buffer_handles.is_empty() {
        return Ok(());
    }

    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;

    // First pass: validate all buffers
    for &buf_handle in buffer_handles {
        let buffer = mixer_get_buffer(buf_handle).ok_or(MixerError::InvalidName)?;
        let buf = buffer.lock();

        if !buf.is_valid() {
            return Err(MixerError::InvalidName);
        }
        if buf.locked {
            return Err(MixerError::InvalidOperation);
        }
        if buf.state != (BufferState::Filled as u32) {
            return Err(MixerError::InvalidOperation);
        }
    }

    // Second pass: queue all buffers
    let mut src = source.lock();
    native::sync(&mut src);

    for &buf_handle in buffer_handles {
        let buffer = mixer_get_buffer(buf_handle).ok_or(MixerError::InvalidName)?;
        let mut buf = buffer.lock();

        // Mark buffer as queued
        buf.state = BufferState::Queued as u32;

        // Add to source's queue
        if let Some(last) = src.last_queued {
            // Link previous last buffer to this one
            let last_buf = mixer_get_buffer(last).ok_or(MixerError::InvalidName)?;
            let mut last_buf = last_buf.lock();
            last_buf.next = Some(buf_handle);
        }

        src.last_queued = Some(buf_handle);

        if src.first_queued.is_none() {
            src.first_queued = Some(buf_handle);
            src.next_queued = Some(buf_handle);
            src.prev_queued = None;
        }

        src.queued_count += 1;
        drop(buf);
        native::queue(&mut src, buf_handle);
    }

    Ok(())
}

/// Unqueue processed buffers from a source
pub fn mixer_source_unqueue_buffers(handle: usize, n: u32) -> Result<Vec<usize>, MixerError> {
    let source = mixer_get_source(handle).ok_or(MixerError::InvalidName)?;
    let mut src = source.lock();

    native::sync(&mut src);
    if n > src.queued_count {
        return Err(MixerError::InvalidOperation);
    }

    let mut unqueued = Vec::with_capacity(n as usize);

    for _ in 0..n {
        let Some(buf_handle) = src.first_queued else {
            break;
        };

        // Check if buffer is still playing
        let buffer = mixer_get_buffer(buf_handle).ok_or(MixerError::InvalidName)?;
        let buf = buffer.lock();

        if buf.state == (BufferState::Playing as u32) {
            return Err(MixerError::InvalidOperation);
        }

        drop(buf); // Release lock before modifying

        // Remove buffer from queue
        if src.next_queued == Some(buf_handle) {
            src.next_queued = src
                .next_queued
                .and_then(|h| mixer_get_buffer(h).and_then(|b| b.lock().next));
        }
        if src.prev_queued == Some(buf_handle) {
            src.prev_queued = None;
        }
        if src.last_queued == Some(buf_handle) {
            src.last_queued = None;
        }

        src.first_queued = src
            .first_queued
            .and_then(|h| mixer_get_buffer(h).and_then(|b| b.lock().next));
        src.queued_count -= 1;

        // Mark buffer as filled
        let buffer = mixer_get_buffer(buf_handle).ok_or(MixerError::InvalidName)?;
        let mut buf = buffer.lock();

        if buf.state == (BufferState::Processed as u32) {
            src.processed_count -= 1;
        }

        buf.state = BufferState::Filled as u32;
        buf.next = None;

        unqueued.push(buf_handle);
    }

    Ok(unqueued)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::mixer::buffer::{mixer_buffer_data, mixer_gen_buffers};

    #[test]
    fn test_gen_sources() {
        let handles = mixer_gen_sources(3).unwrap();
        assert_eq!(handles.len(), 3);
        assert!(mixer_is_source(handles[0]));
        assert!(mixer_is_source(handles[1]));
        assert!(mixer_is_source(handles[2]));
    }

    #[test]
    fn test_delete_sources() {
        let handles = mixer_gen_sources(2).unwrap();
        assert!(mixer_is_source(handles[0]));
        assert!(mixer_is_source(handles[1]));

        mixer_delete_sources(&handles).unwrap();
        assert!(!mixer_is_source(handles[0]));
        assert!(!mixer_is_source(handles[1]));
    }

    #[test]
    fn deleting_a_playing_source_releases_its_buffers_for_sample_retirement() {
        let handle = mixer_gen_sources(1).unwrap()[0];
        let buffers = mixer_gen_buffers(2).unwrap();
        for &buffer in &buffers {
            mixer_buffer_data(
                buffer,
                MixerFormat::Stereo16 as u32,
                &[1; 16],
                44100,
                44100,
                MixerFormat::Stereo16,
            )
            .unwrap();
        }
        mixer_source_queue_buffers(handle, &buffers).unwrap();
        mixer_source_play(handle).unwrap();

        mixer_delete_sources(&[handle]).unwrap();

        assert!(!mixer_is_source(handle));
        for &buffer in &buffers {
            let buffer = mixer_get_buffer(buffer).unwrap();
            assert_eq!(buffer.lock().state, BufferState::Filled as u32);
            assert!(buffer.lock().next.is_none());
        }
        crate::sound::mixer::mixer_delete_buffers(&buffers).unwrap();
    }

    #[test]
    fn test_is_source() {
        let handles = mixer_gen_sources(1).unwrap();
        assert!(mixer_is_source(handles[0]));
        assert!(!mixer_is_source(999));
    }

    #[test]
    fn test_source_new() {
        let src = MixerSource::new();
        assert_eq!(src.magic, MIXER_SRC_MAGIC);
        assert_eq!(src.state, SourceState::Initial);
        assert!(!src.looping);
        assert_eq!(src.gain, MIX_GAIN_ADJ);
        assert_eq!(src.queued_count, 0);
    }

    #[test]
    fn test_source_properties() {
        let handles = mixer_gen_sources(1).unwrap();

        // Test looping
        mixer_set_looping(handles[0], true).unwrap();
        assert_eq!(
            mixer_source_status(handles[0])
                .map(|status| status.looping as i32)
                .unwrap(),
            1
        );

        mixer_set_looping(handles[0], false).unwrap();
        assert_eq!(
            mixer_source_status(handles[0])
                .map(|status| status.looping as i32)
                .unwrap(),
            0
        );

        // Test gain
        mixer_source_f(handles[0], SourceProp::Gain, 0.5).unwrap();
        let gain = mixer_get_source_f(handles[0], SourceProp::Gain).unwrap();
        assert!((gain - 0.5).abs() < 0.001);

        // Test state
        let state = mixer_source_status(handles[0])
            .map(|status| status.state as i32)
            .unwrap();
        assert_eq!(state, SourceState::Initial as i32);
    }

    #[test]
    fn test_source_play() {
        let handles = mixer_gen_sources(1).unwrap();
        mixer_source_play(handles[0]).unwrap();

        let state = mixer_source_status(handles[0])
            .map(|status| status.state as i32)
            .unwrap();
        assert_eq!(state, SourceState::Playing as i32);
    }

    #[test]
    fn play_rewinds_a_naturally_completed_source() {
        let source_handles = mixer_gen_sources(1).unwrap();
        let buffer_handles = mixer_gen_buffers(1).unwrap();
        let source = mixer_get_source(source_handles[0]).unwrap();
        {
            let mut src = source.lock();
            src.state = SourceState::Stopped;
            src.first_queued = Some(buffer_handles[0]);
            src.next_queued = None;
            src.queued_count = 1;
            src.processed_count = 1;
        }

        mixer_source_play(source_handles[0]).unwrap();

        let src = source.lock();
        assert_eq!(src.state, SourceState::Playing);
        assert_eq!(src.next_queued, Some(buffer_handles[0]));
        assert_eq!(src.pos, 0);
    }

    #[test]
    fn test_source_pause() {
        let handles = mixer_gen_sources(1).unwrap();
        mixer_source_play(handles[0]).unwrap();
        mixer_source_pause(handles[0]).unwrap();

        let state = mixer_source_status(handles[0])
            .map(|status| status.state as i32)
            .unwrap();
        assert_eq!(state, SourceState::Paused as i32);
    }

    #[test]
    fn test_source_stop() {
        let handles = mixer_gen_sources(1).unwrap();
        mixer_source_play(handles[0]).unwrap();
        mixer_source_stop(handles[0]).unwrap();

        let state = mixer_source_status(handles[0])
            .map(|status| status.state as i32)
            .unwrap();
        assert_eq!(state, SourceState::Stopped as i32);
    }

    #[test]
    fn test_source_rewind() {
        let handles = mixer_gen_sources(1).unwrap();
        mixer_source_play(handles[0]).unwrap();
        mixer_source_rewind(handles[0]).unwrap();

        let state = mixer_source_status(handles[0])
            .map(|status| status.state as i32)
            .unwrap();
        assert_eq!(state, SourceState::Initial as i32);
    }

    #[test]
    fn test_source_queue_buffers() {
        let src_handles = mixer_gen_sources(1).unwrap();
        let buf_handles = mixer_gen_buffers(2).unwrap();
        let data = vec![0u8; 100];

        mixer_buffer_data(
            buf_handles[0],
            MixerFormat::Mono8 as u32,
            &data,
            44100,
            44100,
            MixerFormat::Mono8,
        )
        .unwrap();

        mixer_buffer_data(
            buf_handles[1],
            MixerFormat::Mono8 as u32,
            &data,
            44100,
            44100,
            MixerFormat::Mono8,
        )
        .unwrap();

        mixer_source_queue_buffers(src_handles[0], &buf_handles).unwrap();

        let queued = mixer_source_status(src_handles[0])
            .map(|status| status.queued as i32)
            .unwrap();
        assert_eq!(queued, 2);
    }

    #[test]
    fn test_source_invalid_handle() {
        let result = mixer_source_play(999);
        assert_eq!(result, Err(MixerError::InvalidName));
    }

    #[test]
    fn test_source_invalid_buffer() {
        let handles = mixer_gen_sources(1).unwrap();
        let result = mixer_set_buffer(handles[0], Some(usize::MAX));
        assert_eq!(result, Err(MixerError::InvalidName));
    }

    #[test]
    fn test_delete_invalid_source() {
        let result = mixer_delete_sources(&[999]);
        assert_eq!(result, Err(MixerError::InvalidName));
    }

    #[test]
    fn test_source_position_defaults() {
        let handles = mixer_gen_sources(1).unwrap();
        let h = handles[0];
        assert!((mixer_get_source_f(h, SourceProp::PositionX).unwrap() - 0.0).abs() < f32::EPSILON);
        assert!((mixer_get_source_f(h, SourceProp::PositionY).unwrap() - 0.0).abs() < f32::EPSILON);
        assert!(
            (mixer_get_source_f(h, SourceProp::PositionZ).unwrap() - (-1.0)).abs() < f32::EPSILON
        );
        mixer_delete_sources(&handles).unwrap();
    }

    #[test]
    fn test_source_position_set_get() {
        let handles = mixer_gen_sources(1).unwrap();
        let h = handles[0];
        mixer_source_f(h, SourceProp::PositionX, 1.5).unwrap();
        mixer_source_f(h, SourceProp::PositionY, 2.5).unwrap();
        mixer_source_f(h, SourceProp::PositionZ, 3.5).unwrap();
        assert!((mixer_get_source_f(h, SourceProp::PositionX).unwrap() - 1.5).abs() < f32::EPSILON);
        assert!((mixer_get_source_f(h, SourceProp::PositionY).unwrap() - 2.5).abs() < f32::EPSILON);
        assert!((mixer_get_source_f(h, SourceProp::PositionZ).unwrap() - 3.5).abs() < f32::EPSILON);
        mixer_delete_sources(&handles).unwrap();
    }

    #[test]
    fn test_source_fv() {
        let handles = mixer_gen_sources(1).unwrap();
        let h = handles[0];
        mixer_source_fv(h, SourceProp::Position, &[10.0, 20.0, 30.0]).unwrap();
        assert!(
            (mixer_get_source_f(h, SourceProp::PositionX).unwrap() - 10.0).abs() < f32::EPSILON
        );
        assert!(
            (mixer_get_source_f(h, SourceProp::PositionY).unwrap() - 20.0).abs() < f32::EPSILON
        );
        assert!(
            (mixer_get_source_f(h, SourceProp::PositionZ).unwrap() - 30.0).abs() < f32::EPSILON
        );
        mixer_delete_sources(&handles).unwrap();
    }

    #[test]
    fn test_position_invalid_handle() {
        assert_eq!(
            mixer_source_f(999, SourceProp::PositionX, 1.0),
            Err(MixerError::InvalidName)
        );
    }
}
