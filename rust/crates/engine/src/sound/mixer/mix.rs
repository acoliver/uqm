// mix.rs - Main mixing logic

//! Main audio mixing logic for the mixer.
//!
//! This module provides the core mixing functionality that combines multiple
//! audio sources into a single output stream.

use crate::sound::mixer::buffer::MixerBuffer;
use crate::sound::mixer::resample::{
    put_sample_int, resample_cubic, resample_linear, resample_nearest,
};
use crate::sound::mixer::source::{mixer_get_source, MixerSource};
use crate::sound::mixer::types::*;
use crate::sound::session::state as session;
use parking_lot::Mutex;
use std::sync::Arc;

/// Mixer state structure
#[derive(Debug)]
pub(crate) struct MixerState {
    last_error: MixerError,
    format: MixerFormat,
    chansize: u32,
    sampsize: u32,
    freq: u32,
    channels: u32,
    quality: MixerQuality,
    flags: MixerFlags,
    active_sources: [Option<usize>; MAX_SOURCES],
}

impl MixerState {
    pub(crate) fn new(
        freq: u32,
        format: MixerFormat,
        quality: MixerQuality,
        flags: MixerFlags,
    ) -> Self {
        let chansize = format.bytes_per_channel();
        let channels = format.channels();
        MixerState {
            last_error: MixerError::NoError,
            format,
            chansize,
            sampsize: format.sample_size(),
            freq,
            channels,
            quality,
            flags,
            active_sources: [None; MAX_SOURCES],
        }
    }
}

/// Initialize the mixer
///
/// Sets up the mixer with the specified audio format and quality settings.
pub fn mixer_init(
    frequency: u32,
    format: MixerFormat,
    quality: MixerQuality,
    flags: MixerFlags,
) -> Result<(), MixerError> {
    let mut state = session().mixer.lock_arc();

    // Already initialized - uninit first
    if state.is_some() {
        drop(state);
        mixer_uninit()?;
        state = session().mixer.lock_arc();
    }

    *state = Some(MixerState::new(frequency, format, quality, flags));

    Ok(())
}

/// Uninitialize the mixer
///
/// Cleans up all mixer state.
pub fn mixer_uninit() -> Result<(), MixerError> {
    let mut state = session().mixer.lock_arc();

    if state.is_none() {
        return Ok(());
    }

    *state = None;

    Ok(())
}

/// Get the last error
pub fn mixer_get_error() -> MixerError {
    let mut state = session().mixer.lock_arc();
    if let Some(ref mut s) = *state {
        let error = s.last_error;
        s.last_error = MixerError::NoError;
        error
    } else {
        MixerError::InvalidOperation
    }
}

/// Check if mixer is initialized
pub fn mixer_is_initialized() -> bool {
    session().mixer.lock_arc().is_some()
}

/// Get the mixer format
pub fn mixer_get_format() -> MixerFormat {
    let state = session().mixer.lock_arc();
    state
        .as_ref()
        .map(|s| s.format)
        .unwrap_or(MixerFormat::Stereo16)
}

/// Get the mixer frequency
pub fn mixer_get_frequency() -> u32 {
    let state = session().mixer.lock_arc();
    state.as_ref().map(|s| s.freq).unwrap_or(44100)
}

/// Get the mixer channels
pub fn mixer_get_channels() -> u32 {
    let state = session().mixer.lock_arc();
    state.as_ref().map(|s| s.channels).unwrap_or(2)
}

/// Get the mixer channel size
pub fn mixer_get_chansize() -> u32 {
    let state = session().mixer.lock_arc();
    state.as_ref().map(|s| s.chansize).unwrap_or(2)
}

/// Get the mixer sample size
pub fn mixer_get_sampsize() -> u32 {
    let state = session().mixer.lock_arc();
    state.as_ref().map(|s| s.sampsize).unwrap_or(4)
}

/// Get the mixer quality
pub fn mixer_get_quality() -> MixerQuality {
    let state = session().mixer.lock_arc();
    state
        .as_ref()
        .map(|s| s.quality)
        .unwrap_or(MixerQuality::Medium)
}

/// Get the mixer flags
pub fn mixer_get_flags() -> MixerFlags {
    let state = session().mixer.lock_arc();
    state.as_ref().map(|s| s.flags).unwrap_or(MixerFlags::None)
}

/// Activate a source (add to active list)
pub fn activate_source(handle: usize) -> Result<(), MixerError> {
    let mut state_guard = session().mixer.lock_arc();
    let state = state_guard.as_mut().ok_or(MixerError::InvalidOperation)?;

    // Check if source is already active
    for active in &state.active_sources {
        if *active == Some(handle) {
            return Ok(());
        }
    }

    // Find empty slot
    for slot in &mut state.active_sources {
        if slot.is_none() {
            *slot = Some(handle);
            return Ok(());
        }
    }

    // No available slot
    state.last_error = MixerError::InvalidOperation;
    Err(MixerError::InvalidOperation)
}

/// Deactivate a source (remove from active list)
pub fn deactivate_source(handle: usize) {
    let mut state_guard = session().mixer.lock_arc();
    if let Some(state) = state_guard.as_mut() {
        for slot in &mut state.active_sources {
            if *slot == Some(handle) {
                *slot = None;
                break;
            }
        }
    }
}

/// Get the next sample from a source
fn get_next_sample(
    _source_handle: usize,
    source: &Arc<Mutex<MixerSource>>,
    left: bool,
) -> Option<f32> {
    let src = source.lock();
    let buf_handle = src.next_queued?;

    let sample_cache = src.sample_cache;
    let pos = src.pos;
    let _count = src.count;
    let gain = src.gain;
    let org_channels = 2; // Will be read from buffer

    drop(src); // Release lock before accessing buffer

    // Get buffer
    let buffer = crate::sound::mixer::buffer::mixer_get_buffer(buf_handle)?;
    let buf = buffer.lock();

    if buf.data.is_none() || buf.size < buf.sampsize {
        return None;
    }

    let mut src = source.lock();

    // For mono sources, duplicate left channel to right
    if !left && org_channels == 1 {
        src.sample_cache = sample_cache;
        return Some(sample_cache * gain);
    }

    // Resample based on quality
    let sample = match mixer_get_quality() {
        MixerQuality::Low => {
            let (s, new_pos) = resample_nearest(&src, &buf, pos, buf.sampsize, left);
            src.pos = new_pos;
            s
        }
        MixerQuality::High => {
            let (s, new_pos) = resample_cubic(&src, &buf, pos, buf.sampsize, left);
            src.pos = new_pos;
            s
        }
        _ => {
            // Medium or Default - use linear
            let (s, new_pos) = resample_linear(&src, &buf, pos, buf.sampsize, left);
            src.pos = new_pos;
            s
        }
    };

    drop(src); // Release lock before accessing buffer again

    // Update buffer state
    let buffer_binding = crate::sound::mixer::buffer::mixer_get_buffer(buf_handle)?;
    let mut buf = buffer_binding.lock();

    let mut src = source.lock();

    if src.pos < buf.size || (left && buf.sampsize != mixer_get_sampsize()) {
        buf.state = BufferState::Playing as u32;
    } else {
        // Buffer exhausted
        buf.state = BufferState::Processed as u32;
        src.pos = 0;
        src.prev_queued = src.next_queued;
        src.next_queued = buf.next;
        src.processed_count += 1;
    }

    src.sample_cache = sample * gain;

    Some(sample * gain)
}

/// Mix audio channels from all active sources
///
/// This is the main mixing function called by the audio callback.
pub fn mixer_mix_channels(stream: &mut [u8]) -> Result<(), MixerError> {
    let Some((chansize, channels, mixer_freq)) = mixer_output_format() else {
        // Not initialized - output silence
        for byte in stream.iter_mut() {
            *byte = 0;
        }
        return Ok(());
    };

    // Get all sources ONCE at the start (like C code does with its mutex)
    let sources = crate::sound::mixer::source::get_all_sources();
    log_mix_diagnostics(&sources);

    // mixer_sampsize is the size of one complete sample (all channels)
    let mixer_sampsize = chansize * channels;

    let mut stream_idx = 0;
    let mut left = true;

    while stream_idx < stream.len() {
        let fullsamp = accumulate_playing_sources(
            &sources,
            left,
            chansize,
            mixer_sampsize,
            channels,
            mixer_freq,
        );

        put_sample_int(
            stream,
            stream_idx,
            chansize,
            clip_sample(fullsamp, chansize),
        );
        stream_idx += chansize as usize;

        // Update left/right flag for stereo
        if channels == 2 {
            left = !left;
        }
    }

    Ok(())
}

/// Report the output format, or `None` when the mixer is not initialized.
///
/// The frequency is returned with it so the mixing loop does not have to
/// re-lock MIXER_STATE once per source per sample.
fn mixer_output_format() -> Option<(u32, u32, u32)> {
    let state = session().mixer.lock_arc();

    let Some(ref s) = *state else {
        static NONE_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NONE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n < 3 || n.is_multiple_of(10000) {
            eprintln!("[MIXER_MIX] state=None (not initialized!), call #{}", n);
        }
        return None;
    };

    let (chansize, channels, freq) = (s.chansize, s.channels, s.freq);

    static SOME_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SOME_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n < 3 {
        eprintln!(
            "[MIXER_MIX] state=Some, freq={}, chansize={}, channels={}",
            freq, chansize, channels
        );
    }

    Some((chansize, channels, freq))
}

/// Occasional snapshot of the source pool, for diagnosing silence.
fn log_mix_diagnostics(sources: &[(usize, Arc<Mutex<MixerSource>>)]) {
    static MIX_DIAG_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mix_n = MIX_DIAG_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if mix_n < 3 || mix_n.is_multiple_of(10000) {
        let states: Vec<_> = sources
            .iter()
            .map(|(h, s)| {
                let g = s.lock();
                (*h, g.state, g.next_queued, g.gain)
            })
            .collect();
        crate::logging::diagnostic(&format!(
            "MIX_DIAG#{}: {} sources: {:?}",
            mix_n,
            sources.len(),
            states
        ));
    }
}

/// Sum one output sample from every playing source.
fn accumulate_playing_sources(
    sources: &[(usize, Arc<Mutex<MixerSource>>)],
    left: bool,
    chansize: u32,
    mixer_sampsize: u32,
    channels: u32,
    mixer_freq: u32,
) -> f32 {
    let mut fullsamp: f32 = 0.0;

    for (_handle, source) in sources {
        // The C mixer holds its src/buf/active locks for the whole callback.
        // Skipping a source because we failed to lock it causes periodic dropouts
        // (heard as crackle), which are much more obvious on bass.
        let mut src_guard = source.lock();

        if src_guard.state != SourceState::Playing {
            continue;
        }

        // Get next buffer handle
        let Some(buf_handle) = src_guard.next_queued else {
            // No buffer queued - stop playback
            src_guard.state = SourceState::Stopped;
            continue;
        };

        let Some(buffer) = crate::sound::mixer::buffer::mixer_get_buffer(buf_handle) else {
            continue;
        };

        let mut buf_guard = buffer.lock();

        if buf_guard.data.is_none() || buf_guard.size == 0 {
            continue;
        }

        let sample = next_source_sample(
            &mut src_guard,
            &buf_guard,
            left,
            chansize,
            channels,
            mixer_freq,
        );

        // Cache sample for mono->stereo duplication
        if left || buf_guard.org_channels != 1 {
            src_guard.sample_cache = sample;
        }

        fullsamp += sample;

        retire_buffer_if_exhausted(
            *_handle,
            &mut src_guard,
            &mut buf_guard,
            left,
            mixer_sampsize,
        );
    }

    fullsamp
}

/// Read the next sample for one source, advancing its position.
fn next_source_sample(
    src_guard: &mut MixerSource,
    buf_guard: &MixerBuffer,
    left: bool,
    chansize: u32,
    channels: u32,
    mixer_freq: u32,
) -> f32 {
    let buf_org_channels = buf_guard.org_channels;

    // Handle mono source on right channel - just use cached sample
    if !left && buf_org_channels == 1 {
        return src_guard.sample_cache;
    }

    let Some(ref data) = buf_guard.data else {
        return 0.0;
    };

    let buf_org_freq = buf_guard.org_freq;
    let buf_size = buf_guard.size;
    let buf_sampsize = buf_guard.sampsize;
    let buf_high = buf_guard.high;
    let buf_low = buf_guard.low;

    log_music_buffer_once(buf_guard, chansize, channels, mixer_freq);

    // Capture pos BEFORE any modifications
    let pos_before = src_guard.pos as usize;

    if mixer_freq == buf_org_freq {
        // ResampleNone (C):
        //   d0 = data + pos;
        //   pos += mixer_chansize;
        //   (void)left;
        //   return sample(d0);
        //
        // This intentionally ignores `left` and simply walks forward by one
        // channel each call. The outer mixer alternates left/right, so for
        // interleaved stereo [L][R][L][R] this naturally yields L0, R0, L1, R1...
        let s = if pos_before + 1 < data.len() && pos_before + 1 < buf_size as usize {
            i16::from_le_bytes([data[pos_before], data[pos_before + 1]])
        } else {
            0
        };

        src_guard.pos += chansize;

        return s as f32 * src_guard.gain;
    }

    // ResampleNearest: d0 = data + pos; d0 += SourceAdvance(left); return sample(d0)
    let return_offset = if buf_org_channels == 2 && channels == 2 && left {
        0usize
    } else {
        let extra = if buf_org_channels == 2 && channels == 2 {
            chansize as usize
        } else {
            0usize
        };
        src_guard.pos += buf_high;
        src_guard.count += buf_low;
        if src_guard.count > 0xFFFF {
            src_guard.count -= 0xFFFF;
            src_guard.pos += buf_sampsize;
        }
        extra
    };

    let read_offset = pos_before + return_offset;

    let s = if read_offset + 1 < data.len() && read_offset < buf_size as usize {
        i16::from_le_bytes([data[read_offset], data[read_offset + 1]])
    } else {
        0
    };

    s as f32 * src_guard.gain
}

/// One-time note when the first 44.1kHz stereo music buffer is seen.
fn log_music_buffer_once(buf_guard: &MixerBuffer, chansize: u32, channels: u32, mixer_freq: u32) {
    static LOGGED_MUSIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if buf_guard.org_freq == 44100
        && buf_guard.org_channels == 2
        && !LOGGED_MUSIC.load(std::sync::atomic::Ordering::Relaxed)
    {
        LOGGED_MUSIC.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(ref data) = buf_guard.data {
            crate::logging::diagnostic(&format!(
                "MUSIC_BUF_DEBUG: org_freq={} org_chans={} chansize={} sampsize={} size={} data.len={} high={} low={} mixer_freq={} mixer_chans={}",
                buf_guard.org_freq, buf_guard.org_channels, chansize, buf_guard.sampsize,
                buf_guard.size, data.len(), buf_guard.high, buf_guard.low, mixer_freq, channels
            ));
        }
    }
}

/// Advance to the next queued buffer once this one is spent.
///
/// Matches the exhaustion logic at mixer.c 1047-1060.
fn retire_buffer_if_exhausted(
    handle: usize,
    src_guard: &mut MixerSource,
    buf_guard: &mut MixerBuffer,
    left: bool,
    mixer_sampsize: u32,
) {
    let buf_size = buf_guard.size;
    let buf_sampsize = buf_guard.sampsize;

    if src_guard.pos < buf_size || (left && buf_sampsize != mixer_sampsize) {
        buf_guard.state = BufferState::Playing as u32;
        return;
    }

    static EXHAUST_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ec = EXHAUST_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if ec < 20 {
        eprintln!("[MIXER_EXHAUST#{}] handle={} pos={} buf_size={} left={} buf_sampsize={} mixer_sampsize={} buf_org_chans={} processed_count={}", ec, handle, src_guard.pos, buf_size, left, buf_sampsize, mixer_sampsize, buf_guard.org_channels, src_guard.processed_count);
    }
    buf_guard.state = BufferState::Processed as u32;
    src_guard.pos = 0;
    src_guard.prev_queued = src_guard.next_queued;
    src_guard.next_queued = buf_guard.next;
    src_guard.processed_count += 1;
}

/// Clip an accumulated sample to the output word size.
fn clip_sample(fullsamp: f32, chansize: u32) -> i32 {
    let clipped = if chansize == 2 {
        fullsamp.clamp(SINT16_MIN, SINT16_MAX)
    } else {
        fullsamp.clamp(SINT8_MIN, SINT8_MAX)
    };
    clipped as i32
}

/// Fake mixing - only process buffer and source states without actual mixing
///
/// This is used for timing purposes without actual audio output.
pub fn mixer_mix_fake(stream: &mut [u8]) -> Result<(), MixerError> {
    let (chansize, channels) = {
        let state = session().mixer.lock_arc();
        let state = state.as_ref().ok_or(MixerError::InvalidOperation)?;
        (state.chansize, state.channels)
    };

    let mut stream_idx = 0;
    let mut left = true;

    // Just advance through all sources without mixing
    while stream_idx < stream.len() {
        let mut active = Vec::new();

        {
            let state_guard = session().mixer.lock_arc();
            if let Some(state) = state_guard.as_ref() {
                for &handle in &state.active_sources {
                    if let Some(h) = handle {
                        active.push(h);
                    }
                }
            }
        }

        for handle in active {
            if let Some(source) = mixer_get_source(handle) {
                // Just advance position, don't get actual sample
                let _ = get_next_sample(handle, &source, left);
            }
        }

        // Write silence
        for i in 0..chansize as usize {
            stream[stream_idx + i] = 128;
        }
        stream_idx += chansize as usize;

        if channels == 2 {
            left = !left;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::test_support::{Probe, ENGINE_TEST_LOCK};

    #[test]
    fn test_mixer_init() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Stereo16,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        assert!(mixer_is_initialized());
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_init_uninit() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        assert!(!mixer_is_initialized());
        mixer_init(
            48000,
            MixerFormat::Mono16,
            MixerQuality::High,
            MixerFlags::None,
        )
        .unwrap();
        assert!(mixer_is_initialized());
        assert_eq!(mixer_get_frequency(), 48000);
        assert_eq!(mixer_get_format(), MixerFormat::Mono16);
        assert_eq!(mixer_get_quality(), MixerQuality::High);
        mixer_uninit().unwrap();
        assert!(!mixer_is_initialized());
    }

    #[test]
    fn test_mixer_reinit() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Stereo16,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        mixer_init(
            48000,
            MixerFormat::Mono16,
            MixerQuality::High,
            MixerFlags::None,
        )
        .unwrap();
        assert_eq!(mixer_get_frequency(), 48000);
        assert_eq!(mixer_get_format(), MixerFormat::Mono16);
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_get_params() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            22050,
            MixerFormat::Stereo8,
            MixerQuality::Low,
            MixerFlags::FakeData,
        )
        .unwrap();
        assert_eq!(mixer_get_frequency(), 22050);
        assert_eq!(mixer_get_format(), MixerFormat::Stereo8);
        assert_eq!(mixer_get_channels(), 2);
        assert_eq!(mixer_get_chansize(), 1);
        assert_eq!(mixer_get_sampsize(), 2);
        assert_eq!(mixer_get_quality(), MixerQuality::Low);
        assert_eq!(mixer_get_flags(), MixerFlags::FakeData);
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_error() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Stereo16,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        // Mix without initialization should succeed and output silence
        mixer_uninit().unwrap();
        let mut stream = vec![0u8; 100];
        let result = mixer_mix_channels(&mut stream);
        assert!(result.is_ok());
        assert!(stream.iter().all(|&b| b == 0));
    }

    #[test]
    fn test_mixer_mix_channels_empty() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Mono8,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        let mut stream = vec![0u8; 10];
        mixer_mix_channels(&mut stream).unwrap();
        // With no active sources, output should be silent (0 for signed audio)
        // The mixing loop writes 0 when there are no sources
        for &byte in &stream {
            assert_eq!(byte, 0);
        }
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_mix_fake() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Mono8,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        let mut stream = vec![0u8; 10];
        mixer_mix_fake(&mut stream).unwrap();
        // Fake mixing writes 128 (silence in unsigned 8-bit)
        for &byte in &stream {
            assert_eq!(byte, 128);
        }
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_mix_channels_mono16() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Mono16,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        let mut stream = vec![0u8; 20]; // 10 samples
        mixer_mix_channels(&mut stream).unwrap();
        // Should be silent (all zeros)
        for i in (0..stream.len()).step_by(2) {
            let sample = i16::from_le_bytes([stream[i], stream[i + 1]]);
            assert_eq!(sample, 0);
        }
        mixer_uninit().unwrap();
    }

    #[test]
    fn test_mixer_mix_channels_stereo16() {
        let _lease = ENGINE_TEST_LOCK.lock();
        let _ = mixer_uninit();
        mixer_init(
            44100,
            MixerFormat::Stereo16,
            MixerQuality::Medium,
            MixerFlags::None,
        )
        .unwrap();
        let mut stream = vec![0u8; 40]; // 10 stereo samples
        mixer_mix_channels(&mut stream).unwrap();
        // Should be silent (all zeros)
        for i in (0..stream.len()).step_by(2) {
            let sample = i16::from_le_bytes([stream[i], stream[i + 1]]);
            assert_eq!(sample, 0);
        }
        mixer_uninit().unwrap();
    }

    #[test]
    fn the_mixer_state_tests_wait_for_the_lock_of_the_pool_they_render() {
        let bodies: [fn(); 9] = [
            test_mixer_init,
            test_mixer_init_uninit,
            test_mixer_reinit,
            test_mixer_get_params,
            test_mixer_error,
            test_mixer_mix_channels_empty,
            test_mixer_mix_fake,
            test_mixer_mix_channels_mono16,
            test_mixer_mix_channels_stereo16,
        ];
        let engine = ENGINE_TEST_LOCK.lock();
        let probes = bodies.map(Probe::spawn);
        let blocked = Probe::all_blocked_for_grace(&probes);
        drop(engine);

        let finished: Vec<bool> = probes.into_iter().map(|p| p.join().is_ok()).collect();
        assert!(blocked, "a mixer state test ran without the engine lock");
        assert_eq!(finished, [true; 9]);
    }
}

/// The sample pipeline below the global source pool: buffers come from the real
/// buffer pool and sources are local, so the expected output depends on nothing
/// another test may be playing.
#[cfg(test)]
mod pipeline_tests {
    use super::*;
    use crate::sound::mixer::buffer::{mixer_buffer_data, mixer_delete_buffers, mixer_gen_buffers};

    const MONO16: u32 = 0x0017_0102;
    const STEREO16: u32 = 0x0017_0202;

    fn le16(samples: &[i16]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    /// A buffer of 16-bit PCM at the mixer's own frequency, ready to play.
    fn filled_buffer(format: u32, samples: &[i16]) -> usize {
        let handle = mixer_gen_buffers(1).unwrap()[0];
        mixer_buffer_data(
            handle,
            format,
            &le16(samples),
            44100,
            44100,
            MixerFormat::Stereo16,
        )
        .unwrap();
        handle
    }

    fn playing_source(first: Option<usize>, gain: f32) -> Arc<Mutex<MixerSource>> {
        let mut source = MixerSource::new();
        source.state = SourceState::Playing;
        source.gain = gain;
        source.first_queued = first;
        source.next_queued = first;
        Arc::new(Mutex::new(source))
    }

    /// Mono output: every read is a left read of one 16-bit channel.
    fn mono_output(sources: &[(usize, Arc<Mutex<MixerSource>>)], frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|_| accumulate_playing_sources(sources, true, 2, 2, 1, 44100))
            .collect()
    }

    #[test]
    fn output_is_clamped_to_the_word_size_and_truncated_toward_zero() {
        assert_eq!(clip_sample(40000.0, 2), 32767);
        assert_eq!(clip_sample(-40000.0, 2), -32768);
        assert_eq!(clip_sample(12345.9, 2), 12345);
        assert_eq!(clip_sample(-12345.9, 2), -12345);
        assert_eq!(clip_sample(300.0, 1), 127);
        assert_eq!(clip_sample(-300.0, 1), -128);
        assert_eq!(clip_sample(-5.5, 1), -5);
    }

    #[test]
    fn interleaved_stereo_is_walked_one_channel_at_a_time_with_gain() {
        let buffer = filled_buffer(STEREO16, &[100, -200, 300, -400]);
        let source = playing_source(Some(buffer), 0.5);
        let sources = [(1, source.clone())];

        // Alternating left/right reads L0, R0, L1, R1 straight from the data.
        let heard: Vec<f32> = (0..4)
            .map(|i| accumulate_playing_sources(&sources, i % 2 == 0, 2, 4, 2, 44100))
            .collect();
        assert_eq!(heard, [50.0, -100.0, 150.0, -200.0]);
        mixer_delete_buffers(&[buffer]).ok();
    }

    #[test]
    fn a_mono_buffer_is_heard_on_both_channels() {
        let buffer = filled_buffer(MONO16, &[1000, -2000]);
        let source = playing_source(Some(buffer), 1.0);
        let sources = [(1, source)];

        let heard: Vec<f32> = (0..4)
            .map(|i| accumulate_playing_sources(&sources, i % 2 == 0, 2, 4, 2, 44100))
            .collect();
        // The right channel repeats the sample the left channel just read.
        assert_eq!(heard, [1000.0, 1000.0, -2000.0, -2000.0]);
        mixer_delete_buffers(&[buffer]).ok();
    }

    #[test]
    fn sources_add_and_only_playing_sources_are_heard() {
        let first = filled_buffer(MONO16, &[20000, 20000]);
        let second = filled_buffer(MONO16, &[15000, -5000]);
        let mut sources = vec![
            (1, playing_source(Some(first), 1.0)),
            (2, playing_source(Some(second), 1.0)),
        ];
        let paused = playing_source(Some(first), 1.0);
        paused.lock().state = SourceState::Paused;
        sources.push((3, paused));

        let heard = mono_output(&sources, 2);
        // Frames are not clipped here; clipping is applied once to the total.
        assert_eq!(heard, [35000.0, 15000.0]);
        mixer_delete_buffers(&[first, second]).ok();
    }

    #[test]
    fn a_source_with_nothing_queued_stops_and_a_missing_buffer_is_skipped() {
        let idle = playing_source(None, 1.0);
        let dangling = playing_source(Some(usize::MAX), 1.0);
        let sources = [(1, idle.clone()), (2, dangling.clone())];

        assert_eq!(
            accumulate_playing_sources(&sources, true, 2, 2, 1, 44100),
            0.0
        );
        assert_eq!(idle.lock().state, SourceState::Stopped);
        assert_eq!(
            dangling.lock().state,
            SourceState::Playing,
            "a source whose buffer vanished keeps its state and is simply silent"
        );
    }

    #[test]
    fn an_exhausted_buffer_hands_over_to_the_next_one_in_the_queue() {
        let first = filled_buffer(MONO16, &[1, 2]);
        let second = filled_buffer(MONO16, &[30, 40]);
        crate::sound::mixer::buffer::mixer_get_buffer(first)
            .unwrap()
            .lock()
            .next = Some(second);
        let source = playing_source(Some(first), 1.0);
        let sources = [(1, source.clone())];

        let heard = mono_output(&sources, 4);
        assert_eq!(heard, [1.0, 2.0, 30.0, 40.0]);

        let source = source.lock();
        assert_eq!(source.processed_count, 2, "both buffers have been consumed");
        assert_eq!(source.prev_queued, Some(second));
        assert_eq!(source.next_queued, None);
        assert_eq!(source.pos, 0);
        drop(source);
        let first_state = crate::sound::mixer::buffer::mixer_get_buffer(first)
            .unwrap()
            .lock()
            .state;
        assert_eq!(first_state, BufferState::Processed as u32);
        mixer_delete_buffers(&[first, second]).ok();
    }

    #[test]
    fn retiring_waits_until_the_read_position_reaches_the_end() {
        let handle = filled_buffer(MONO16, &[1, 2, 3]);
        let buffer = crate::sound::mixer::buffer::mixer_get_buffer(handle).unwrap();
        let mut source = MixerSource::new();
        source.next_queued = Some(handle);
        let mut guard = buffer.lock();
        guard.next = Some(99);

        source.pos = 4;
        retire_buffer_if_exhausted(7, &mut source, &mut guard, true, 2);
        assert_eq!(guard.state, BufferState::Playing as u32);
        assert_eq!(source.processed_count, 0);
        assert_eq!(source.next_queued, Some(handle));

        source.pos = 6;
        retire_buffer_if_exhausted(7, &mut source, &mut guard, true, 2);
        assert_eq!(guard.state, BufferState::Processed as u32);
        assert_eq!(source.processed_count, 1);
        assert_eq!(source.prev_queued, Some(handle));
        assert_eq!(source.next_queued, Some(99));
        assert_eq!(source.pos, 0);
        drop(guard);
        mixer_delete_buffers(&[handle]).ok();
    }

    #[test]
    fn half_rate_audio_repeats_each_frame_to_fill_the_mixer_rate() {
        let handle = mixer_gen_buffers(1).unwrap()[0];
        mixer_buffer_data(
            handle,
            MONO16,
            &le16(&[10, 20, 30]),
            22050,
            44100,
            MixerFormat::Mono16,
        )
        .unwrap();
        let buffer = crate::sound::mixer::buffer::mixer_get_buffer(handle).unwrap();
        let guard = buffer.lock();
        let mut source = MixerSource::new();
        source.gain = 1.0;

        let heard: Vec<f32> = (0..6)
            .map(|_| next_source_sample(&mut source, &guard, true, 2, 1, 44100))
            .collect();
        assert_eq!(heard, [10.0, 10.0, 20.0, 20.0, 30.0, 30.0]);
        drop(guard);
        mixer_delete_buffers(&[handle]).ok();
    }

    #[test]
    fn reading_past_the_data_yields_silence_instead_of_panicking() {
        let handle = filled_buffer(MONO16, &[7]);
        let buffer = crate::sound::mixer::buffer::mixer_get_buffer(handle).unwrap();
        let guard = buffer.lock();
        let mut source = MixerSource::new();
        source.gain = 1.0;
        source.pos = 2;
        assert_eq!(
            next_source_sample(&mut source, &guard, true, 2, 1, 44100),
            0.0
        );
        assert_eq!(source.pos, 4, "the position still advances");
        drop(guard);
        mixer_delete_buffers(&[handle]).ok();
    }
}
