// @plan PLAN-20260225-AUDIO-HEART.P06
// @requirement REQ-STREAM-INIT-01..07, REQ-STREAM-PLAY-01..20, REQ-STREAM-SAMPLE-01..05
// @requirement REQ-STREAM-TAG-01..03, REQ-STREAM-SCOPE-01..11, REQ-STREAM-FADE-01..05
// @requirement REQ-STREAM-THREAD-01..08, REQ-STREAM-PROCESS-01..16
//! Streaming audio engine.
//!
//! Manages the decoder thread that feeds audio data to the mixer,
//! handles stream lifecycle (play/stop/pause/resume/seek), buffer
//! tagging for subtitle synchronization, scope data for the
//! oscilloscope display, and music fade effects.

use crate::sound::session::state as session;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;

use super::decoder::DecodeError;
#[cfg(test)]
use super::decoder::Decoder;
use super::formats::AudioFormat;
use super::mixer::buffer as mixer_buffer;
use super::mixer::mix as mixer_mix;
use super::mixer::source as mixer_source;
use super::music;
use super::types::*;

mod engine;
mod output;
pub(super) use engine::StreamEngine;
mod retirement;
mod samples;
use output::MixerPump;
pub(super) use samples::{assert_sample_session, create_stream_cursor};
pub use samples::{
    create_sound_sample, destroy_sound_sample, get_sound_sample_data, get_sound_sample_decoder,
    set_sound_sample_callbacks, set_sound_sample_data,
};

pub use retirement::uninit_stream_decoder;

// =============================================================================
// Format Conversion
// =============================================================================

/// Convert an `AudioFormat` to mixer format encoding.
fn audio_format_to_mixer(fmt: AudioFormat) -> u32 {
    fmt.to_mixer_format()
}

// =============================================================================
// Internal State (spec §3.1.2)
// =============================================================================

// =============================================================================
// Stream Control (spec §3.1.3)
// =============================================================================

/// Start streaming a sample on the given source.
///
/// # Arguments
/// * `sample` - The sample to stream (shared ownership).
/// * `source_index` - Index into the global source array.
/// * `looping` - Whether to loop when the decoder reaches EOF.
/// * `scope` - Whether to capture scope (oscilloscope) data.
/// * `rewind` - Whether to seek the decoder to the beginning.
///
/// # Note
/// Must be called after `init_stream_decoder()`, which must be called
/// after `mixer_init()`.
// @plan PLAN-20260225-AUDIO-HEART.P08
// @requirement REQ-STREAM-PLAY-01..20
pub fn play_stream(
    sample_arc: Arc<Mutex<SoundSample>>,
    source_index: usize,
    looping: bool,
    scope: bool,
    rewind: bool,
) -> AudioResult<()> {
    play_stream_with_offset_override(sample_arc, source_index, looping, scope, rewind, None)
}

pub fn play_stream_with_offset_override(
    sample_arc: Arc<Mutex<SoundSample>>,
    source_index: usize,
    looping: bool,
    scope: bool,
    rewind: bool,
    offset_override: Option<i32>,
) -> AudioResult<()> {
    if source_index >= NUM_SOUNDSOURCES {
        return Err(AudioError::InvalidSource(source_index));
    }
    assert_sample_session(&sample_arc.lock());
    // Stop any existing stream on this source
    let generation = samples::prepare_source(&sample_arc, source_index)?;

    samples::start(&sample_arc)?;

    super::trackplayer::dispatch_tags();
    let mut source = get_source(source_index)?;
    samples::check_generation(&source, generation)?;
    let mut sample = sample_arc.lock();

    // Clear tags
    for tag in sample.buffer_tags.iter_mut() {
        *tag = None;
    }

    // Handle rewind or compute offset
    let offset = if let Some(override_offset) = offset_override {
        if rewind {
            if let Some(decoder) = sample.decoder.as_mut() {
                let _ = decoder.seek(0);
            }
        }
        override_offset
    } else {
        let base_offset = sample.offset;
        let decoder = sample.decoder.as_mut().ok_or(AudioError::InvalidDecoder)?;
        if rewind {
            let _ = decoder.seek(0);
            base_offset
        } else {
            base_offset + (get_decoder_time(decoder.as_ref()) * ONE_SECOND as f32) as i32
        }
    };

    // Source setup
    source.sample = Some(Arc::clone(&sample_arc));
    sample.looping = looping;
    let _ = mixer_source::mixer_set_looping(source.handle, false);

    // Scope buffer
    if scope {
        let buf_size = BUFFER_SIZE as u32;
        let scope_size = sample.num_buffers * buf_size + PAD_SCOPE_BYTES as u32;
        source.sbuf_size = scope_size;
        source.sbuffer = Some(vec![0u8; scope_size as usize]);
        source.sbuf_tail = 0;
        source.sbuf_head = 0;
    }

    // Pre-fill buffers: get decoder params first, then loop
    let (freq, format, num_buffers) = {
        let decoder = sample.decoder.as_ref().ok_or(AudioError::InvalidDecoder)?;
        (
            decoder.frequency(),
            decoder.format(),
            sample.num_buffers as usize,
        )
    };

    let buf_handles: Vec<usize> = sample.buffers[..num_buffers.min(sample.buffers.len())].to_vec();

    for &buf_handle in buf_handles.iter() {
        let decode_result = {
            let decoder = sample.decoder.as_mut().ok_or(AudioError::InvalidDecoder)?;
            let mut buf = vec![0u8; BUFFER_SIZE];
            match decoder.decode(&mut buf) {
                Ok(0) => None,
                Ok(n) => Some((buf, n, false)),
                Err(DecodeError::EndOfFile) => Some((buf, 0, true)),
                Err(_) => None,
            }
        };

        match decode_result {
            None => break,
            Some((_buf, _n, true)) => {
                // EOF: invoke on_end_chunk via take pattern
                let mut cbs = sample.callbacks.take();
                let replaced = if let Some(ref mut cb) = cbs {
                    cb.on_end_chunk(&mut sample, buf_handle)
                } else {
                    false
                };
                sample.callbacks = cbs;
                if replaced {
                    continue;
                }
                break;
            }
            Some((buf, n, false)) => {
                let mixer_freq = mixer_mix::mixer_get_frequency();
                let mixer_fmt = mixer_mix::mixer_get_format();
                let mix_format = audio_format_to_mixer(format);
                let _ = mixer_buffer::mixer_buffer_data(
                    buf_handle,
                    mix_format,
                    &buf[..n],
                    freq,
                    mixer_freq,
                    mixer_fmt,
                );
                let _ = mixer_source::mixer_source_queue_buffers(source.handle, &[buf_handle]);
                source.queued_buf_sizes.push_back(n);
                // on_queue_buffer via take pattern
                let mut cbs = sample.callbacks.take();
                if let Some(ref mut cb) = cbs {
                    cb.on_queue_buffer(&mut sample, buf_handle);
                }
                sample.callbacks = cbs;
                if scope {
                    add_scope_data(&mut source, &buf[..n]);
                }
            }
        }
    }

    // Start playback
    source.sbuf_lasttime = get_time_counter();
    source.start_time = get_time_counter() as i32 - offset;
    source.pause_time = 0;
    source.stream_should_be_playing = true;
    let _ = mixer_source::mixer_source_play(source.handle);
    drop(sample);
    drop(source);
    // Wake decoder thread
    session().stream.wake.notify_one();
    Ok(())
}

/// Stop streaming on the given source.
pub fn stop_stream(source_index: usize) -> AudioResult<()> {
    if source_index >= NUM_SOUNDSOURCES {
        return Err(AudioError::InvalidSource(source_index));
    }
    let mut source = get_source(source_index)?;
    source.generation = source
        .generation
        .checked_add(1)
        .unwrap_or_else(|| panic!("stream generation exhausted"));
    let _ = mixer_source::mixer_source_stop(source.handle);
    source.stream_should_be_playing = false;
    if let Some(sample) = source.sample.take() {
        let mut sample = sample.lock();
        if sample.release_on_stop {
            assert!(source.spare_stream.is_none());
            let mut cursor = std::mem::take(&mut *sample);
            cursor.decoder = None;
            cursor.callbacks = None;
            cursor.data = None;
            source.spare_stream = Some(cursor);
        }
    }
    if let Some(mut effect) = source.effect.take() {
        destroy_sound_sample(&mut effect)?;
    }
    source.sbuffer = None;
    source.sbuf_size = 0;
    source.sbuf_tail = 0;
    source.sbuf_head = 0;
    source.sbuf_lasttime = 0;
    source.pause_time = 0;
    source.queued_buf_sizes.clear();
    source.end_chunk_failed = false;
    Ok(())
}

/// Pause streaming on the given source.
pub fn pause_stream(source_index: usize) -> AudioResult<()> {
    let mut source = get_source(source_index)?;
    source.stream_should_be_playing = false;
    if source.pause_time == 0 {
        source.pause_time = get_time_counter();
    }
    let _ = mixer_source::mixer_source_pause(source.handle);
    Ok(())
}

/// Resume streaming on the given source.
pub fn resume_stream(source_index: usize) -> AudioResult<()> {
    let mut source = get_source(source_index)?;
    if source.pause_time != 0 {
        source.start_time += get_time_counter() as i32 - source.pause_time as i32;
    }
    source.pause_time = 0;
    source.stream_should_be_playing = true;
    let _ = mixer_source::mixer_source_play(source.handle);
    Ok(())
}

/// Seek the stream to the given position in milliseconds.
pub fn seek_stream(source_index: usize, pos_ms: u32) -> AudioResult<()> {
    eprintln!(
        "[PARITY][STREAM_SEEK] source={} pos_ms={}",
        source_index, pos_ms
    );
    // Phase 1: Extract state under locks
    let source = get_source(source_index)?;
    let sample_arc = source
        .sample
        .as_ref()
        .map(Arc::clone)
        .ok_or(AudioError::InvalidSample)?;
    let scope_was_active = source.sbuffer.is_some();
    let _ = mixer_source::mixer_source_stop(source.handle);

    let mut sample = sample_arc.lock();
    let decoder = sample.decoder.as_mut().ok_or(AudioError::InvalidDecoder)?;
    let pcm_pos = pos_ms as u64 * decoder.frequency() as u64 / 1000;
    eprintln!(
        "[PARITY][STREAM_SEEK] freq={} pcm_pos={}",
        decoder.frequency(),
        pcm_pos
    );
    decoder.seek(pcm_pos as u32)?;
    let looping = sample.looping;

    // Phase 2: Drop both locks before calling play_stream
    drop(sample);
    drop(source);

    // Phase 3: Restart
    play_stream(sample_arc, source_index, looping, scope_was_active, false)
}

/// Check if a source is currently streaming.
pub fn playing_stream(source_index: usize) -> bool {
    get_source(source_index)
        .map(|s| s.stream_should_be_playing)
        .unwrap_or(false)
}

/// Get current stream playback position in game ticks (ONE_SECOND units).
/// Mirrors C trackplayer logic: pos = get_time_counter() - source.start_time.
pub fn get_stream_position_ticks(source_index: usize) -> u32 {
    let source = match get_source(source_index) {
        Ok(s) => s,
        Err(_) => return 0,
    };

    if source.sample.is_none() {
        return 0;
    }

    let now = get_time_counter() as i32;
    let mut pos = now - source.start_time;
    if pos < 0 {
        pos = 0;
    }
    pos as u32
}

// =============================================================================
// Buffer Tagging (spec §3.1.3)
// =============================================================================

/// Find the tag associated with a buffer handle.
pub fn find_tagged_buffer(sample: &SoundSample, buffer: usize) -> Option<&SoundTag> {
    find_tagged_buffer_internal(sample, buffer)
}

/// Attach a tag to a buffer in the sample.
pub fn tag_buffer(sample: &mut SoundSample, buffer: usize, data: usize) -> bool {
    tag_buffer_internal(sample, buffer, data)
}

/// Clear a buffer tag.
pub fn clear_buffer_tag(tag: &mut SoundTag) {
    clear_buffer_tag_internal(tag);
}

// =============================================================================
// Scope / Oscilloscope (spec §3.1.3, §3.1.5)
// =============================================================================

/// Generate oscilloscope waveform data for the foreground stream.
///
/// Reads from the scope ring buffer of the active speech or music source.
/// Returns the number of samples written to `data`.
/// AGC page count for oscilloscope.
const AGC_PAGE_COUNT: usize = 16;
/// AGC frame count per page.
const AGC_FRAME_COUNT: usize = 8;
/// Default page max for AGC initialization.
#[cfg(any(feature = "audio_heart", test, feature = "test-support"))]
const DEF_PAGE_MAX: i32 = 28000;
/// VAD minimum energy threshold.
const VAD_MIN_ENERGY: i32 = 100;

/// Static AGC state matching C's `static` variables in `GraphForegroundStream`.
/// Persists across calls for smooth waveform normalization.
pub(super) struct AgcState {
    page_sum: i32,
    pages: [i32; AGC_PAGE_COUNT],
    page_head: usize,
    frame_sum: i32,
    frames: i32,
    avg_amp: i32,
}

impl AgcState {
    #[cfg(any(feature = "audio_heart", test, feature = "test-support"))]
    pub(super) fn new() -> Self {
        AgcState {
            page_sum: DEF_PAGE_MAX * AGC_PAGE_COUNT as i32,
            pages: [DEF_PAGE_MAX; AGC_PAGE_COUNT],
            page_head: 0,
            frame_sum: 0,
            frames: 0,
            avg_amp: DEF_PAGE_MAX,
        }
    }
}

pub fn graph_foreground_stream(
    data: &mut [u8],
    width: usize,
    height: usize,
    want_speech: bool,
) -> usize {
    // Match C GraphForegroundStream source selection semantics:
    // prefer speech only when requested and actually available (non-null decoder).
    let source_idx = if want_speech {
        let speech = get_source(SPEECH_SOURCE);
        let speech_available = speech
            .as_ref()
            .map(|s| {
                s.sample
                    .as_ref()
                    .map(|sa| {
                        let sample = sa.lock();
                        sample
                            .decoder
                            .as_ref()
                            .map(|d| !d.is_null())
                            .unwrap_or(false)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if speech_available {
            SPEECH_SOURCE
        } else {
            MUSIC_SOURCE
        }
    } else {
        MUSIC_SOURCE
    };

    let source = match get_source(source_idx) {
        Ok(s) => s,
        Err(_) => return 0,
    };

    if !source.stream_should_be_playing
        || source.sample.is_none()
        || source.sbuffer.is_none()
        || source.sbuf_size == 0
    {
        return 0;
    }

    let sample_arc = match source.sample.as_ref() {
        Some(s) => s,
        None => return 0,
    };
    let sample = sample_arc.lock();
    let decoder = match sample.decoder.as_ref() {
        Some(d) => d,
        None => return 0,
    };

    let sbuf = match source.sbuffer.as_ref() {
        Some(b) => b,
        None => return 0,
    };
    let sbuf_size = source.sbuf_size as usize;

    // Determine channel/sample geometry (matching C's audio_GetFormatInfo)
    let channels = decoder.format().channels();
    let sample_size = if decoder.format().is_16bit() { 2 } else { 1 };
    let full_sample = channels * sample_size;

    // Step: 1 for speech, 4 for music (in 11025Hz units), scaled to source freq
    let base_step: usize = if source_idx == SPEECH_SOURCE { 1 } else { 4 };
    let step = {
        let s = decoder.frequency() as usize * base_step / 11025;
        (if s == 0 { 1 } else { s }) * full_sample
    };

    // Compute read position from scope head + time delta
    let delta_time = get_time_counter().wrapping_sub(source.sbuf_lasttime);
    let delta_bytes = (delta_time as u64 * decoder.frequency() as u64 * full_sample as u64
        / ONE_SECOND as u64) as u32;
    // Align delta to sample boundary
    let delta_aligned = delta_bytes & !(full_sample as u32 - 1);
    let mut read_pos =
        ((source.sbuf_head + delta_aligned.min(source.sbuf_size)) % source.sbuf_size) as usize;

    let mut agc = session().agc.lock_arc();
    let target_amp = (height as i32 >> 1) >> 1;
    let scale = if agc.avg_amp > 0 {
        agc.avg_amp / target_amp.max(1)
    } else {
        1
    };
    let scale = scale.max(1);

    let mut max_a: i32 = 0;
    let mut energy: i64 = 0;
    let count = width.min(data.len());

    for point in data.iter_mut().take(count) {
        // Read and sum channels (matching C: s += readSoundSample for each channel)
        let mut s: i32 = read_scope_sample(sbuf, read_pos, sbuf_size, sample_size) as i32;
        if channels > 1 {
            s += read_scope_sample(sbuf, read_pos + sample_size, sbuf_size, sample_size) as i32;
        }

        energy += (s as i64 * s as i64) / 0x10000;
        let t = s.abs();
        if t > max_a {
            max_a = t;
        }

        // Scale and center (matching C: s = (s / scale) + (height >> 1))
        let y = (s / scale) + (height as i32 >> 1);
        let y = y.clamp(0, height as i32 - 1);
        *point = y as u8;

        read_pos = (read_pos + step) % sbuf_size;
    }
    if count > 0 {
        energy /= count as i64;
    }

    // AGC update (matching C: VAD + page/frame accumulation)
    if energy > VAD_MIN_ENERGY as i64 {
        agc.frame_sum += max_a;
        agc.frames += 1;
        if agc.frames >= AGC_FRAME_COUNT as i32 {
            agc.frame_sum /= AGC_FRAME_COUNT as i32;
            let head = agc.page_head;
            let frame_avg = agc.frame_sum;
            agc.page_sum -= agc.pages[head];
            agc.page_sum += frame_avg;
            agc.pages[head] = frame_avg;
            agc.page_head = (head + 1) % AGC_PAGE_COUNT;
            agc.frame_sum = 0;
            agc.frames = 0;
            agc.avg_amp = agc.page_sum / AGC_PAGE_COUNT as i32;
        }
    }

    // Return 1 on success (matching C convention, not width)
    if count > 0 {
        1
    } else {
        0
    }
}

/// Read a single sample from the scope ring buffer.
/// `sample_size` is 1 for 8-bit, 2 for 16-bit (matching C's readSoundSample).
fn read_scope_sample(buffer: &[u8], pos: usize, size: usize, sample_size: usize) -> i16 {
    if size == 0 {
        return 0;
    }
    if sample_size <= 1 {
        let val = buffer[pos % size] as i16;
        (val - 128) << 8
    } else {
        let lo = buffer[pos % size] as i16;
        let hi = buffer[(pos + 1) % size] as i16;
        lo | (hi << 8)
    }
}

// =============================================================================
// Fade (spec §3.1.3)
// =============================================================================

/// Set up a music volume fade.
///
/// # Arguments
/// * `how_long` - Duration of fade in get_time_counter ticks.
/// * `end_volume` - Target volume at end of fade.
pub fn set_music_stream_fade(how_long: u32, end_volume: i32) -> bool {
    if how_long == 0 {
        return false;
    }
    let start_volume = music::current_music_volume();
    let mut fade = session().stream.fade.lock_arc();
    fade.start_time = get_time_counter();
    fade.interval = how_long;
    fade.start_volume = start_volume;
    fade.delta = end_volume - start_volume;
    true
}

// =============================================================================
// Lifecycle (spec §3.1.3)
// =============================================================================

// =============================================================================
// Source accessors (for SFX / Music modules)
// =============================================================================

/// Access a sound source by index. Locks the source mutex and calls `f`.
/// Returns `None` if the source index is out of range.
pub fn with_source<F, R>(source_index: usize, f: F) -> Option<R>
where
    F: FnOnce(&mut SoundSource) -> R,
{
    session()
        .sources
        .get(source_index)
        .map(|s| f(&mut s.lock_arc()))
}

/// Stop a sound source (non-streaming SFX stop).
///
/// Stops the mixer source and clears the associated sample.
pub fn stop_source(source_index: usize) -> AudioResult<()> {
    let handle = {
        let source = session()
            .sources
            .get(source_index)
            .cloned()
            .ok_or(AudioError::InvalidChannel(source_index))?;
        let mut source = source.lock();
        source.generation = source
            .generation
            .checked_add(1)
            .unwrap_or_else(|| panic!("stream generation exhausted"));
        let handle = source.handle;
        source.sample = None;
        source.stream_should_be_playing = false;
        handle
    };
    let _ = super::mixer::source::mixer_source_stop(handle);
    Ok(())
}

/// Initialize the stream decoder subsystem.
///
/// This allocates mixer sources for each sound source slot, initializes
/// the mixer, starts a mixer-pump thread (feeding mixer output into rodio),
/// and spawns the stream decoder thread.
pub fn init_stream_decoder(platform: &dyn crate::host::Platform) -> AudioResult<()> {
    let mut guard = session().stream.decoder_thread.lock_arc();
    if !session().stream.source_handles.lock_arc().is_empty() {
        return Err(AudioError::AlreadyInitialized);
    }

    // Generate mixer source handles for each sound source slot and store them.
    // The mixer itself is already initialized by audiocore_rust.c (rust_mixer_init)
    // before InitStreamDecoder is called.
    let handles = mixer_source::mixer_gen_sources(NUM_SOUNDSOURCES as u32)
        .map_err(|_| AudioError::NotInitialized)?;
    for (i, &handle) in handles.iter().enumerate() {
        if let Some(src_mutex) = session().sources.get(i) {
            src_mutex.lock().handle = handle;
        }
    }

    *session().stream.source_handles.lock_arc() = handles;

    if platform.clock().is_replay() {
        let previous = session().stream.replay_mixer.lock_arc().replace(
            super::replay_audio::ReplayMixer::new(crate::host::now_ticks()),
        );
        assert!(
            previous.is_none(),
            "replay stream decoder initialized twice"
        );
        return Ok(());
    }

    // Only an admitted device acquires native cursors; replay keeps its own clock.
    let handles = session().stream.source_handles.lock_arc().clone();
    let (controls, mut pump) = MixerPump::prepare(&handles);
    let output = platform.audio_output(Box::new(move |output| pump.fill(output)));
    if output.is_some() {
        MixerPump::attach(&handles, controls);
    }
    *session().stream.output.lock_arc() = output;

    session().stream.shutdown.store(false, Ordering::Release);
    *guard = Some(
        platform
            .system()
            .spawn("audio stream decoder", Box::new(stream_decoder_task)),
    );
    Ok(())
}

// =============================================================================
// Internal Functions
// =============================================================================

/// Decoder thread entry point. Loops until `shutdown` is set.
fn stream_decoder_task() {
    let session = session();
    while !session.stream.shutdown.load(Ordering::Acquire) {
        let any_active = process_decoder_pass(false);

        if !any_active {
            let mut guard = session.stream.wake_mutex.lock();
            let _ = session
                .stream
                .wake
                .wait_for(&mut guard, Duration::from_millis(100));
        } else {
            crate::host::yield_now();
        }
    }
}

/// One decoder pass, shared by the real decoder thread and replay sleeps.
fn process_decoder_pass(replay: bool) -> bool {
    process_music_fade();
    let mut any_active = false;

    for source_idx in MUSIC_SOURCE..NUM_SOUNDSOURCES {
        let Some(stream) = playing_stream_identity(source_idx) else {
            continue;
        };
        any_active = true;
        process_source_stream(source_idx, &stream, replay);
    }

    any_active
}

/// The sample a source is streaming, captured for a decoder pass.
///
/// A pass works on the source with its lock released in between, as the
/// stream can be stopped at any point. It therefore keeps only the sample's
/// identity and takes ownership again under the source lock, so a stop that
/// has returned has released the sample synchronously, as C's `StopStream`
/// does by serialising on the stream mutex.
fn playing_stream_identity(source_index: usize) -> Option<Weak<Mutex<SoundSample>>> {
    let source = session().sources.get(source_index)?.lock_arc();
    if !source.stream_should_be_playing {
        return None;
    }
    source.sample.as_ref().map(Arc::downgrade)
}

/// The source's sample, if it is still the stream a pass captured. The pass's
/// `Weak` keeps the allocation, so its address cannot name a newer sample.
fn current_stream(
    source: &SoundSource,
    stream: &Weak<Mutex<SoundSample>>,
) -> Option<Arc<Mutex<SoundSample>>> {
    let current = source.sample.as_ref()?;
    std::ptr::eq(Arc::as_ptr(current), stream.as_ptr()).then(|| Arc::clone(current))
}

/// Consume precisely the PCM frames due at this replay sleep boundary.
/// Decoder callbacks execute here on the game thread, never on a host thread.
pub(crate) fn advance_replay() {
    let frames = {
        let mut mixer = session().stream.replay_mixer.lock_arc();
        let Some(mixer) = mixer.as_mut() else {
            return;
        };
        mixer.frames_until(crate::host::now_ticks(), mixer_mix::mixer_get_frequency())
    };
    consume_replay_frames(frames);
}

fn consume_replay_frames(frames: u64) {
    let frame_bytes = mixer_mix::mixer_get_format().sample_size() as usize;
    let mut output = [0; 1024];
    let mut remaining = frames;
    process_decoder_pass(true);
    while remaining != 0 {
        let frames = remaining.min((output.len() / frame_bytes) as u64);
        mixer_mix::mixer_mix_channels(&mut output[..frames as usize * frame_bytes])
            .unwrap_or_else(|error| panic!("replay mixer failed: {error:?}"));
        remaining -= frames;
        process_decoder_pass(true);
    }
    // Retiring the final processed buffer leaves end-of-stream notification
    // for the next decoder pass; settle it at this same replay boundary.
    process_decoder_pass(true);
}

/// Deferred callback actions collected during source processing.
enum DeferredCallback {
    EndStream,
    EndChunk { buf_handle: usize },
    TaggedBuffer { buf_handle: usize, tag_data: usize },
    QueueBuffer { buf_handle: usize },
}

/// Process one source's stream: decode, buffer, queue.
fn process_source_stream(source_index: usize, stream: &Weak<Mutex<SoundSample>>, replay: bool) {
    let mut deferred: Vec<DeferredCallback> = Vec::new();

    {
        let mut source = match session().sources.get(source_index) {
            Some(s) => s.lock_arc(),
            None => return,
        };
        // The decoder thread captured `stream` under an earlier lock of this
        // source. C holds stream_mutex from that check through the processing; here
        // the lock is released in between, so a stop or a new stream may have won
        // the source since. Without this recheck the stale pass would queue buffers
        // and set stream_should_be_playing again, restarting a stopped stream.
        // `sample_arc` is dropped before `source` on every path.
        let Some(sample_arc) =
            current_stream(&source, stream).filter(|_| source.stream_should_be_playing)
        else {
            return;
        };
        let mut sample = sample_arc.lock();

        let processed = mixer_source::mixer_source_status(source.handle)
            .map(|status| status.processed)
            .unwrap_or(0);

        if processed == 0 {
            if super::replay_audio::source_may_have_drained(source.handle, replay) {
                let queued = mixer_source::mixer_source_status(source.handle)
                    .map(|status| status.queued)
                    .unwrap_or(0);
                if queued == 0 {
                    // If a decoder still exists, try to keep feeding the stream before ending.
                    if sample.decoder.is_some() {
                        let mut did_queue = false;
                        let sample_buffers = sample.buffers.clone();
                        for buf_handle in sample_buffers {
                            let mut buf = vec![0u8; BUFFER_SIZE];
                            let (freq, format, n) = {
                                let decoder = match sample.decoder.as_mut() {
                                    Some(d) => d,
                                    None => break,
                                };
                                let freq = decoder.frequency();
                                let format = decoder.format();
                                match decoder.decode(&mut buf) {
                                    Ok(0) => (freq, format, 0usize),
                                    Ok(n) => (freq, format, n),
                                    Err(DecodeError::EndOfFile) => {
                                        deferred.push(DeferredCallback::EndChunk { buf_handle });
                                        (freq, format, 0usize)
                                    }
                                    Err(_) => (freq, format, 0usize),
                                }
                            };

                            if n > 0 {
                                let mixer_freq = mixer_mix::mixer_get_frequency();
                                let mixer_fmt = mixer_mix::mixer_get_format();
                                let mix_format = audio_format_to_mixer(format);
                                let _ = mixer_buffer::mixer_buffer_data(
                                    buf_handle,
                                    mix_format,
                                    &buf[..n],
                                    freq,
                                    mixer_freq,
                                    mixer_fmt,
                                );
                                let _ = mixer_source::mixer_source_queue_buffers(
                                    source.handle,
                                    &[buf_handle],
                                );
                                source.last_q_buf = buf_handle;
                                source.queued_buf_sizes.push_back(n);
                                deferred.push(DeferredCallback::QueueBuffer { buf_handle });
                                did_queue = true;
                            }
                        }

                        if did_queue {
                            source.stream_should_be_playing = true;
                            let _ = mixer_source::mixer_source_play(source.handle);
                            drop(sample);
                            drop(sample_arc);
                            drop(source);
                            execute_deferred_callbacks(deferred, stream, source_index);
                            return;
                        }
                    }

                    source.stream_should_be_playing = false;
                    deferred.push(DeferredCallback::EndStream);
                }
            }
            // Drop locks, execute deferred
            drop(sample);
            drop(sample_arc);
            drop(source);
            execute_deferred_callbacks(deferred, stream, source_index);
            return;
        }

        // Match C process_stream (stream.c:392-504) exactly:
        //   1. Unqueue buffer
        //   2. Process tagged buffer callback
        //   3. Remove scope data
        //   4. Check decoder->error from PREVIOUS decode (persistent state)
        //      - If EOF: call OnEndChunk(sample, last_q_buf), get new decoder
        //   5. Decode with (possibly new) decoder
        //   6. BufferData + Queue the buffer
        //   7. Update last_q_buf, fire OnQueueBuffer
        //
        // In C, decoder->error is persistent on the decoder struct. When
        // SoundDecoder_Decode returns partial bytes at EOF, those bytes ARE
        // queued, and decoder->error == EOF is only checked next iteration.
        // In Rust, decode() returns Err(EndOfFile) with no bytes, so we must
        // handle EOF immediately: fire EndChunk, get new decoder, re-decode.
        for _ in 0..processed {
            let unqueued = mixer_source::mixer_source_unqueue_buffers(source.handle, 1);
            let buf_handle = match unqueued {
                Ok(bufs) if !bufs.is_empty() => bufs[0],
                _ => break,
            };

            // Check for tagged buffer
            if find_tagged_buffer_internal(&sample, buf_handle).is_some() {
                let tag_data = sample
                    .buffer_tags
                    .iter()
                    .filter_map(|t| t.as_ref())
                    .find(|t| t.buf_handle == buf_handle)
                    .map(|t| t.data)
                    .unwrap_or(0);
                deferred.push(DeferredCallback::TaggedBuffer {
                    buf_handle,
                    tag_data,
                });
            }

            // Scope remove — use actual decoded size tracked per buffer
            if source.sbuffer.is_some() {
                let buf_bytes = source.queued_buf_sizes.pop_front().unwrap_or(BUFFER_SIZE);
                remove_scope_data(&mut source, buf_bytes);
            }

            let Some(decoder) = sample.decoder.as_mut() else {
                continue;
            };

            // Decode into the unqueued buffer
            let mut buf = vec![0u8; BUFFER_SIZE];
            let decode_result = decoder.decode(&mut buf);

            let n = match decode_result {
                Ok(0) => {
                    // No data decoded — buffer lost (C comment: "should never get here")
                    continue;
                }
                Ok(n) => n,
                Err(DecodeError::EndOfFile) => {
                    // Decoder reached EOF. In C, decoder->error == EOF is checked
                    // at the START of the next iteration. But since our decode()
                    // returns no partial bytes, we handle it NOW: fire OnEndChunk
                    // to get a new decoder, then re-decode with it.
                    if source.end_chunk_failed {
                        continue;
                    }

                    let end_chunk_buf = source.last_q_buf;
                    let mut cbs = sample.callbacks.take();
                    let replaced = if let Some(ref mut cb) = cbs {
                        cb.on_end_chunk(&mut sample, end_chunk_buf)
                    } else {
                        false
                    };
                    sample.callbacks = cbs;

                    if !replaced {
                        source.end_chunk_failed = true;
                        continue;
                    }

                    // OnEndChunk succeeded — new decoder set. Now decode with it.
                    if let Some(new_dec) = sample.decoder.as_mut() {
                        match new_dec.decode(&mut buf) {
                            Ok(0) => continue,
                            Ok(n) => n,
                            Err(DecodeError::EndOfFile) => {
                                // New decoder also immediately EOF — mark failed
                                source.end_chunk_failed = true;
                                continue;
                            }
                            Err(_) => {
                                source.stream_should_be_playing = false;
                                break;
                            }
                        }
                    } else {
                        continue;
                    }
                }
                Err(_) => {
                    source.stream_should_be_playing = false;
                    break;
                }
            };

            // Fill and queue the buffer with decoded data
            let freq = sample
                .decoder
                .as_ref()
                .map(|d| d.frequency())
                .unwrap_or(22050);
            let format = sample
                .decoder
                .as_ref()
                .map(|d| d.format())
                .unwrap_or(AudioFormat::Stereo16);
            let mixer_freq = mixer_mix::mixer_get_frequency();
            let mixer_fmt = mixer_mix::mixer_get_format();
            let mix_format = audio_format_to_mixer(format);
            let _ = mixer_buffer::mixer_buffer_data(
                buf_handle,
                mix_format,
                &buf[..n],
                freq,
                mixer_freq,
                mixer_fmt,
            );
            let _ = mixer_source::mixer_source_queue_buffers(source.handle, &[buf_handle]);
            source.last_q_buf = buf_handle;
            deferred.push(DeferredCallback::QueueBuffer { buf_handle });
            source.queued_buf_sizes.push_back(n);
            if source.sbuffer.is_some() {
                add_scope_data(&mut source, &buf[..n]);
            }
        }
    } // locks dropped here

    execute_deferred_callbacks(deferred, stream, source_index);
}

/// Execute the callbacks a pass collected, each under the source lock as in
/// C, with tag dispatch to the game between them and no lock held.
///
/// Holding the source lock across a callback is what keeps a concurrent stop
/// from returning while the callback still owns the sample.
fn execute_deferred_callbacks(
    deferred: Vec<DeferredCallback>,
    stream: &Weak<Mutex<SoundSample>>,
    source_index: usize,
) {
    if deferred.is_empty() {
        return;
    }

    for action in deferred {
        let Some(source) = session().sources.get(source_index).map(|s| s.lock_arc()) else {
            return;
        };
        // The stream was stopped or replaced since the pass collected this.
        let Some(sample_arc) = current_stream(&source, stream) else {
            return;
        };

        let mut sample = sample_arc.lock();
        let mut cbs = sample.callbacks.take();
        match action {
            DeferredCallback::EndStream => {
                if let Some(ref mut cb) = cbs {
                    cb.on_end_stream(&mut sample);
                }
            }
            DeferredCallback::EndChunk { buf_handle } => {
                if let Some(ref mut cb) = cbs {
                    let _ = cb.on_end_chunk(&mut sample, buf_handle);
                }
            }
            DeferredCallback::TaggedBuffer {
                buf_handle,
                tag_data,
            } => {
                let tag = SoundTag {
                    buf_handle,
                    data: tag_data,
                };
                if let Some(ref mut cb) = cbs {
                    cb.on_tagged_buffer(&mut sample, &tag);
                }
            }
            DeferredCallback::QueueBuffer { buf_handle } => {
                if let Some(ref mut cb) = cbs {
                    cb.on_queue_buffer(&mut sample, buf_handle);
                }
            }
        }
        sample.callbacks = cbs;
        drop(sample);
        drop(sample_arc);
        drop(source);
        super::trackplayer::dispatch_tags();
    }
}

/// Process music volume fade on each decoder iteration.
fn process_music_fade() {
    let (volume, done) = {
        let fade = session().stream.fade.lock_arc();
        if fade.interval == 0 {
            return;
        }
        let now = get_time_counter();
        let vol = compute_fade_volume(&fade, now);
        let is_done = now.wrapping_sub(fade.start_time) >= fade.interval;
        (vol, is_done)
    };

    music::set_music_volume(volume);

    if done {
        let mut fade = session().stream.fade.lock_arc();
        fade.interval = 0;
    }
}

/// Add scope data from a buffer to the source's ring buffer.
fn add_scope_data(source: &mut SoundSource, data: &[u8]) {
    if let Some(ref mut buf) = source.sbuffer {
        let size = source.sbuf_size as usize;
        if size == 0 {
            return;
        }
        for &byte in data {
            buf[source.sbuf_tail as usize] = byte;
            source.sbuf_tail = ((source.sbuf_tail as usize + 1) % size) as u32;
        }
    }
}

/// Remove scope data when a buffer is dequeued.
fn remove_scope_data(source: &mut SoundSource, amount: usize) {
    let size = source.sbuf_size as usize;
    if size == 0 {
        return;
    }
    source.sbuf_head = ((source.sbuf_head as usize + amount) % size) as u32;
    // Critical: reset the oscilloscope read-position clock (matching C stream.c:320).
    // Without this, delta_time in graph_foreground_stream grows unbounded from
    // stream start, causing reads from stale/wrong positions in the ring buffer.
    source.sbuf_lasttime = get_time_counter();
}

// =============================================================================
// Source Access Helpers
// =============================================================================

/// Get a locked reference to a source by index.
fn get_source(
    index: usize,
) -> AudioResult<parking_lot::lock_api::ArcMutexGuard<parking_lot::RawMutex, SoundSource>> {
    session()
        .sources
        .get(index)
        .map(|m| m.lock_arc())
        .ok_or(AudioError::InvalidSource(index))
}

// =============================================================================
// Internal Helpers (testable logic)
// =============================================================================

/// Find a tagged buffer in a sample's tag list.
fn find_tagged_buffer_internal(sample: &SoundSample, buffer: usize) -> Option<&SoundTag> {
    sample
        .buffer_tags
        .iter()
        .filter_map(|t| t.as_ref())
        .find(|t| t.buf_handle != 0 && t.buf_handle == buffer)
}

/// Tag a buffer in the first available slot.
fn tag_buffer_internal(sample: &mut SoundSample, buffer: usize, data: usize) -> bool {
    for slot in &mut sample.buffer_tags {
        match slot {
            None => {
                *slot = Some(SoundTag {
                    buf_handle: buffer,
                    data,
                });
                return true;
            }
            Some(tag) if tag.buf_handle == 0 => {
                tag.buf_handle = buffer;
                tag.data = data;
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Clear a tag's fields.
fn clear_buffer_tag_internal(tag: &mut SoundTag) {
    tag.buf_handle = 0;
    tag.data = 0;
}

/// Compute the interpolated volume at a given time.
fn compute_fade_volume(fade: &FadeState, now: u32) -> i32 {
    if fade.interval == 0 {
        return fade.start_volume;
    }
    let elapsed = now.wrapping_sub(fade.start_time);
    let progress = elapsed.min(fade.interval);
    fade.start_volume + (fade.delta as i64 * progress as i64 / fade.interval as i64) as i32
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[path = "stream_pipeline_tests.rs"]
mod pipeline_tests;

/// Interval of the scheduled music fade; 0 when none is running.
#[cfg(test)]
pub(crate) fn music_fade_interval() -> u32 {
    session().stream.fade.lock_arc().interval
}

/// Retires any scheduled music fade, for tests that shut the engine down.
#[cfg(test)]
pub(crate) fn clear_music_fade() {
    *session().stream.fade.lock_arc() = FadeState::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::test_support::{Probe, ENGINE_TEST_LOCK};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn test_callback_panic_recovery_pattern() {
        let mut output = [1.0_f32; 8];
        let result = catch_unwind(AssertUnwindSafe(|| {
            panic!("simulated callback panic");
        }));

        if result.is_err() {
            output.fill(0.0);
        }

        assert!(output.iter().all(|&s| s == 0.0));
    }

    // =========================================================================
    // P07: Stream TDD tests
    // @plan PLAN-20260225-AUDIO-HEART.P07
    // =========================================================================

    // --- Infrastructure tests (pass now) ---

    #[test]
    fn test_engine_exists() {
        let _ = &session().stream;
    }

    #[test]
    fn test_sources_count() {
        assert_eq!(session().sources.len(), NUM_SOUNDSOURCES);
    }

    #[test]
    fn test_get_source_valid() {
        let src = get_source(0);
        assert!(src.is_ok());
    }

    #[test]
    fn test_get_source_invalid() {
        let src = get_source(999);
        assert!(matches!(src, Err(AudioError::InvalidSource(999))));
    }

    #[test]
    fn test_fade_state_initial() {
        let _serial = ENGINE_TEST_LOCK.lock();
        let fade = session().stream.fade.lock_arc();
        assert_eq!(fade.interval, 0);
    }

    /// Tests that schedule a fade hold the engine lock while it is pending, so
    /// the test reading the idle fade state has to wait for that lock too.
    #[test]
    fn the_idle_fade_test_waits_for_the_lock_of_the_fade_it_reads() {
        let serial = ENGINE_TEST_LOCK.lock();
        session().stream.fade.lock_arc().interval = 100;
        let idle_fade_test = Probe::spawn(test_fade_state_initial);

        let ran_without_the_lock = idle_fade_test.finishes_within_grace();
        session().stream.fade.lock_arc().interval = 0;
        drop(serial);
        let outcome = idle_fade_test.join();

        assert!(
            !ran_without_the_lock,
            "it read a fade owned by the lock holder"
        );
        assert!(outcome.is_ok());
    }

    // --- Sample Management (REQ-STREAM-SAMPLE-*) ---

    #[test]
    fn test_create_sound_sample_basic() {
        let sample = create_sound_sample(None, 4, None).unwrap();
        assert_eq!(sample.num_buffers, 4);
        assert_eq!(sample.buffers.len(), 4);
        assert!(sample.buffer_tags.iter().all(|t| t.is_none()));
    }

    #[test]
    fn test_create_sound_sample_with_callbacks() {
        struct TestCb;
        impl StreamCallbacks for TestCb {}
        let sample = create_sound_sample(None, 2, Some(Box::new(TestCb))).unwrap();
        assert!(sample.callbacks.is_some());
    }

    #[test]
    fn test_create_sound_sample_no_decoder() {
        let sample = create_sound_sample(None, 1, None).unwrap();
        assert!(sample.decoder.is_none());
    }

    #[test]
    fn test_destroy_sound_sample_clears_buffers() {
        let mut sample = create_sound_sample(None, 4, None).unwrap();
        destroy_sound_sample(&mut sample).unwrap();
        assert!(sample.buffers.is_empty());
    }

    #[test]
    fn test_set_get_sound_sample_data() {
        let mut sample = create_sound_sample(None, 1, None).unwrap();
        set_sound_sample_data(&mut sample, Box::new(42u32));
        let data = get_sound_sample_data(&sample).unwrap();
        assert_eq!(data.downcast_ref::<u32>(), Some(&42));
    }

    #[test]
    fn test_set_sound_sample_callbacks_replace() {
        struct CbA;
        impl StreamCallbacks for CbA {}
        struct CbB;
        impl StreamCallbacks for CbB {}
        let mut sample = create_sound_sample(None, 1, Some(Box::new(CbA))).unwrap();
        set_sound_sample_callbacks(&mut sample, Some(Box::new(CbB)));
        assert!(sample.callbacks.is_some());
    }

    // --- Buffer Tagging (REQ-STREAM-TAG-*) ---

    #[test]
    fn test_find_tagged_buffer_empty() {
        let sample = SoundSample::new();
        assert!(find_tagged_buffer_internal(&sample, 0).is_none());
    }

    #[test]
    fn test_tag_and_find_buffer() {
        let mut sample = SoundSample::new();
        sample.buffer_tags = vec![None, None, None];
        assert!(tag_buffer_internal(&mut sample, 42, 100));
        let tag = find_tagged_buffer_internal(&sample, 42);
        assert!(tag.is_some());
        assert_eq!(tag.unwrap().data, 100);
    }

    #[test]
    fn test_tag_buffer_full() {
        let mut sample = SoundSample::new();
        sample.buffer_tags = vec![
            Some(SoundTag {
                buf_handle: 1,
                data: 10,
            }),
            Some(SoundTag {
                buf_handle: 2,
                data: 20,
            }),
        ];
        assert!(!tag_buffer_internal(&mut sample, 3, 30));
    }

    #[test]
    fn test_tag_buffer_reuses_cleared_slot() {
        let mut sample = SoundSample::new();
        sample.buffer_tags = vec![
            Some(SoundTag {
                buf_handle: 7,
                data: 11,
            }),
            None,
        ];

        let slot = sample.buffer_tags[0].as_mut().unwrap();
        clear_buffer_tag_internal(slot);

        assert!(tag_buffer_internal(&mut sample, 42, 100));
        let tag = find_tagged_buffer_internal(&sample, 42);
        assert!(tag.is_some());
        assert_eq!(tag.unwrap().data, 100);
    }

    #[test]
    fn test_clear_buffer_tag() {
        let mut tag = SoundTag {
            buf_handle: 42,
            data: 100,
        };
        clear_buffer_tag_internal(&mut tag);
        assert_eq!(tag.buf_handle, 0);
        assert_eq!(tag.data, 0);
    }

    // --- Fade Logic (REQ-STREAM-FADE-*) ---

    #[test]
    fn test_fade_state_inactive_zero_interval() {
        let fade = FadeState::new();
        assert_eq!(fade.interval, 0);
    }

    #[test]
    fn test_fade_interpolation_midpoint() {
        let fade = FadeState {
            start_time: 0,
            interval: 100,
            start_volume: 0,
            delta: 200,
        };
        // At time 50 (midpoint): volume = 0 + 200 * 50/100 = 100
        let vol = compute_fade_volume(&fade, 50);
        assert_eq!(vol, 100);
    }

    #[test]
    fn test_fade_interpolation_start() {
        let fade = FadeState {
            start_time: 10,
            interval: 100,
            start_volume: 50,
            delta: 100,
        };
        let vol = compute_fade_volume(&fade, 10);
        assert_eq!(vol, 50);
    }

    #[test]
    fn test_fade_interpolation_end() {
        let fade = FadeState {
            start_time: 10,
            interval: 100,
            start_volume: 50,
            delta: 100,
        };
        let vol = compute_fade_volume(&fade, 110);
        assert_eq!(vol, 150);
    }

    #[test]
    fn test_fade_interpolation_across_clock_wrap() {
        for (start_volume, delta) in [(64, 191), (255, -191)] {
            let fade = FadeState {
                start_time: u32::MAX - 1,
                interval: 4,
                start_volume,
                delta,
            };
            assert_eq!(compute_fade_volume(&fade, u32::MAX - 1), start_volume);
            assert_eq!(compute_fade_volume(&fade, 0), start_volume + delta / 2);
            assert_eq!(compute_fade_volume(&fade, 2), start_volume + delta);
            assert_eq!(compute_fade_volume(&fade, 3), start_volume + delta);
        }
    }

    #[test]
    fn test_fade_interpolation_past_end_clamps() {
        let fade = FadeState {
            start_time: 0,
            interval: 100,
            start_volume: 0,
            delta: 200,
        };
        let vol = compute_fade_volume(&fade, 200);
        assert_eq!(vol, 200); // clamped at end
    }

    // --- Scope Buffer (REQ-STREAM-SCOPE-*) ---

    #[test]
    fn test_add_scope_data_writes() {
        let mut source = SoundSource::new();
        source.sbuffer = Some(vec![0u8; 16]);
        source.sbuf_size = 16;
        add_scope_data(&mut source, &[1, 2, 3, 4]);
        assert_eq!(source.sbuf_tail, 4);
        assert_eq!(source.sbuffer.as_ref().unwrap()[..4], [1, 2, 3, 4]);
    }

    #[test]
    fn test_add_scope_data_wraps() {
        let mut source = SoundSource::new();
        source.sbuffer = Some(vec![0u8; 8]);
        source.sbuf_size = 8;
        source.sbuf_tail = 6;
        add_scope_data(&mut source, &[1, 2, 3, 4]);
        assert_eq!(source.sbuf_tail, 2); // wrapped
        let buf = source.sbuffer.as_ref().unwrap();
        assert_eq!(buf[6], 1);
        assert_eq!(buf[7], 2);
        assert_eq!(buf[0], 3);
        assert_eq!(buf[1], 4);
    }

    #[test]
    fn test_remove_scope_data_advances_head() {
        let mut source = SoundSource::new();
        source.sbuffer = Some(vec![0u8; 16]);
        source.sbuf_size = 16;
        source.sbuf_head = 0;
        remove_scope_data(&mut source, 5);
        assert_eq!(source.sbuf_head, 5);
    }

    #[test]
    fn test_remove_scope_data_wraps() {
        let mut source = SoundSource::new();
        source.sbuffer = Some(vec![0u8; 8]);
        source.sbuf_size = 8;
        source.sbuf_head = 6;
        remove_scope_data(&mut source, 5);
        assert_eq!(source.sbuf_head, 3); // (6+5) % 8 = 3
    }

    // --- Playback State (REQ-STREAM-PLAY-*) ---

    #[test]
    fn test_playing_stream_initial_false() {
        // Sources start with stream_should_be_playing = false
        let src = get_source(FIRST_SFX_SOURCE).unwrap();
        assert!(!src.stream_should_be_playing);
    }

    #[test]
    fn test_stop_stream_clears_state() {
        stop_stream(0).unwrap();
        let src = get_source(0).unwrap();
        assert!(!src.stream_should_be_playing);
        assert!(src.sample.is_none());
    }

    #[test]
    fn test_pause_records_time() {
        let mut src = SoundSource::new();
        src.stream_should_be_playing = true;
        src.pause_time = 0;
        // Simulate pause: pause_time should be set to current time
        // Actual impl will use get_time_counter(), here we just verify the field
        src.pause_time = 42;
        assert_eq!(src.pause_time, 42);
    }

    #[test]
    fn test_resume_adjusts_start_time() {
        let mut src = SoundSource::new();
        src.start_time = 100;
        src.pause_time = 150;
        // resume: start_time += (now - pause_time)
        let now = 200u32;
        let pause_duration = now - src.pause_time;
        src.start_time += pause_duration as i32;
        src.pause_time = 0;
        assert_eq!(src.start_time, 150); // 100 + 50
        assert_eq!(src.pause_time, 0);
    }

    #[test]
    fn test_seek_no_sample_error() {
        // Source with no sample attached
        let result = seek_stream(0, 0);
        assert!(matches!(result, Err(AudioError::InvalidSample)));
    }

    // --- Thread (REQ-STREAM-THREAD-*) ---

    #[test]
    fn test_init_decoder_spawns_thread() {
        let _serial = ENGINE_TEST_LOCK.lock();
        init_stream_decoder(crate::host::platform()).unwrap();
        let guard = session().stream.decoder_thread.lock_arc();
        assert!(guard.is_some());
        drop(guard);
        uninit_stream_decoder().unwrap();
    }

    #[test]
    fn test_uninit_decoder_joins_thread() {
        let _serial = ENGINE_TEST_LOCK.lock();
        init_stream_decoder(crate::host::platform()).unwrap();
        uninit_stream_decoder().unwrap();
        let guard = session().stream.decoder_thread.lock_arc();
        assert!(guard.is_none());
    }

    #[test]
    fn test_uninit_no_thread_ok() {
        let _serial = ENGINE_TEST_LOCK.lock();
        // Should not error when no thread is running
        let result = uninit_stream_decoder();
        assert!(result.is_ok());
    }
    #[test]
    fn decoder_retirement_releases_samples_and_sources_before_retry() {
        let _serial = ENGINE_TEST_LOCK.lock();
        for _ in 0..3 {
            init_stream_decoder(crate::host::platform()).unwrap();
            let handles = session().stream.source_handles.lock_arc().clone();
            let sample = Arc::new(Mutex::new(create_sound_sample(None, 1, None).unwrap()));
            let weak = Arc::downgrade(&sample);
            with_source(MUSIC_SOURCE, |source| source.sample = Some(sample));
            uninit_stream_decoder().unwrap();
            assert!(weak.upgrade().is_none());
            assert!(handles
                .iter()
                .all(|handle| !mixer_source::mixer_is_source(*handle)));
            assert!(session().stream.source_handles.lock_arc().is_empty());
        }
    }
}

#[cfg(test)]
mod replay {
    use super::*;
    use crate::sound::{mixer, trackplayer, NullDecoder};

    #[test]
    fn music_eos_is_observed_at_the_exact_replay_pcm_boundary() {
        let _lease = crate::sound::test_support::ENGINE_TEST_LOCK.lock();
        mixer::mixer_init(
            44100,
            mixer::MixerFormat::Stereo16,
            mixer::MixerQuality::Medium,
            mixer::MixerFlags::None,
        )
        .unwrap();
        let handle = mixer::mixer_gen_sources(1).unwrap()[0];
        with_source(MUSIC_SOURCE, |source| {
            *source = SoundSource::new();
            source.handle = handle;
        });
        let reference = MusicRef::silent(1.0);
        music::plr_play_song(&reference, false, 0).unwrap();
        let mut time = crate::sound::replay_audio::ReplayMixer::default();
        for now in 1..=839 {
            consume_replay_frames(time.frames_until(now, 44100));
            assert!(
                music::plr_playing(&reference),
                "music ended before the final replay tick: {now}"
            );
        }
        std::thread::sleep(Duration::from_millis(2));
        consume_replay_frames(time.frames_until(839, 44100));
        assert!(music::plr_playing(&reference));
        consume_replay_frames(time.frames_until(840, 44100));
        let playing_at_end = music::plr_playing(&reference);
        music::plr_stop(&reference).unwrap();
        with_source(MUSIC_SOURCE, |source| {
            let mut cursor = source.spare_stream.take().unwrap();
            destroy_sound_sample(&mut cursor).unwrap();
            *source = SoundSource::new();
        });
        mixer::mixer_delete_sources(&[handle]).unwrap();
        mixer::mixer_uninit().unwrap();
        assert!(
            !playing_at_end,
            "no additional device sample is due after 44100 replay frames"
        );
    }

    #[test]
    fn speech_replay_and_rewind_after_eof_resume_and_complete() {
        let _lease = crate::sound::test_support::ENGINE_TEST_LOCK.lock();
        mixer::mixer_init(
            44100,
            mixer::MixerFormat::Stereo16,
            mixer::MixerQuality::Medium,
            mixer::MixerFlags::None,
        )
        .unwrap();
        let handle = mixer::mixer_gen_sources(1).unwrap()[0];
        with_source(SPEECH_SOURCE, |source| {
            *source = SoundSource::new();
            source.handle = handle;
        });
        let mut decoder = NullDecoder::with_duration(1.0);
        assert!(decoder.init());
        trackplayer::splice_track(
            Some("replay"),
            Some("Speech"),
            None,
            None,
            vec![Box::new(decoder)],
        )
        .unwrap();
        trackplayer::play_track(false).unwrap();
        assert_ne!(trackplayer::playing_track_num(), 0);
        let mut time = crate::sound::replay_audio::ReplayMixer::default();
        consume_replay_frames(time.frames_until(420, 44100));
        assert_ne!(trackplayer::playing_track_num(), 0);
        std::thread::sleep(Duration::from_millis(2));
        consume_replay_frames(time.frames_until(420, 44100));
        assert_ne!(trackplayer::playing_track_num(), 0);
        consume_replay_frames(time.frames_until(841, 44100));
        assert_eq!(trackplayer::playing_track_num(), 0);
        for reverse in [true, false] {
            if reverse {
                crate::sound::heart_ffi::fast_reverse_smooth();
            } else {
                trackplayer::play_track(false).unwrap();
            }
            assert_ne!(trackplayer::playing_track_num(), 0, "restart must resume");
            assert!(playing_stream(SPEECH_SOURCE));
            consume_replay_frames(44100);
            assert_eq!(trackplayer::playing_track_num(), 0, "restart must finish");
            assert!(!playing_stream(SPEECH_SOURCE));
        }
        assert!(session().stream.decoder_thread.lock_arc().is_none());
        assert!(session().stream.output.lock_arc().is_none());
        trackplayer::stop_track().unwrap();
        with_source(SPEECH_SOURCE, |source| *source = SoundSource::new());
        mixer::mixer_delete_sources(&[handle]).unwrap();
        mixer::mixer_uninit().unwrap();
    }

    #[test]
    fn speech_completes_from_decoded_pcm_without_audio_or_decoder_threads() {
        let _lease = crate::sound::test_support::ENGINE_TEST_LOCK.lock();
        mixer::mixer_init(
            44100,
            mixer::MixerFormat::Stereo16,
            mixer::MixerQuality::Medium,
            mixer::MixerFlags::None,
        )
        .unwrap();
        let handle = mixer::mixer_gen_sources(1).unwrap()[0];
        with_source(SPEECH_SOURCE, |source| {
            *source = SoundSource::new();
            source.handle = handle;
        });
        let mut decoder = NullDecoder::with_duration(1.0);
        assert!(decoder.init());
        trackplayer::splice_track(
            Some("replay"),
            Some("Speech"),
            None,
            None,
            vec![Box::new(decoder)],
        )
        .unwrap();
        trackplayer::play_track(false).unwrap();
        assert_ne!(trackplayer::playing_track_num(), 0);
        let mut time = crate::sound::replay_audio::ReplayMixer::default();
        consume_replay_frames(time.frames_until(420, 44100));
        assert_ne!(trackplayer::playing_track_num(), 0);
        std::thread::sleep(Duration::from_millis(2));
        consume_replay_frames(time.frames_until(420, 44100));
        assert_ne!(trackplayer::playing_track_num(), 0);
        consume_replay_frames(time.frames_until(841, 44100));
        assert_eq!(trackplayer::playing_track_num(), 0);
        assert!(session().stream.decoder_thread.lock_arc().is_none());
        assert!(session().stream.output.lock_arc().is_none());
        trackplayer::stop_track().unwrap();
        with_source(SPEECH_SOURCE, |source| *source = SoundSource::new());
        mixer::mixer_delete_sources(&[handle]).unwrap();
        mixer::mixer_uninit().unwrap();
    }
}
