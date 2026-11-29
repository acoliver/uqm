use super::{get_source, stop_stream};
use crate::sound::{
    decoder::Decoder, mixer::buffer as mixer_buffer, session::state as session, types::*,
};
use parking_lot::Mutex;
use std::sync::{Arc, Weak};

// =============================================================================
// Sample Lifecycle (spec §3.1.3)
// =============================================================================

/// Create a new sound sample with the given decoder and buffer count.
///
/// # Arguments
/// * `decoder` - Optional decoder for the audio data.
/// * `num_buffers` - Number of mixer buffers to allocate.
/// * `callbacks` - Optional stream callbacks.
// @plan PLAN-20260225-AUDIO-HEART.P08
// @requirement REQ-STREAM-SAMPLE-01..05
pub fn create_sound_sample(
    decoder: Option<Box<dyn Decoder>>,
    num_buffers: u32,
    callbacks: Option<Box<dyn StreamCallbacks + Send>>,
) -> AudioResult<SoundSample> {
    let buffers = mixer_buffer::mixer_gen_buffers(num_buffers)?;
    let buffer_tags: Vec<Option<SoundTag>> = (0..num_buffers as usize).map(|_| None).collect();
    Ok(SoundSample {
        decoder,
        length: 0.0,
        buffers,
        storage: Some(session().mixer_buffers.clone()),
        release_on_stop: false,
        num_buffers,
        buffer_tags,
        offset: 0,
        looping: false,
        data: None,
        callbacks,
    })
}

pub(in crate::sound) fn create_stream_cursor(
    decoder: Box<dyn Decoder>,
    source_index: usize,
) -> AudioResult<Arc<Mutex<SoundSample>>> {
    stop_stream(source_index)?;
    let mut source = get_source(source_index)?;
    let mut cursor = match source.spare_stream.take() {
        Some(cursor) => cursor,
        None => create_sound_sample(None, 64, None)?,
    };
    cursor.decoder = Some(decoder);
    cursor.release_on_stop = true;
    cursor.offset = 0;
    cursor.looping = false;
    cursor.buffer_tags.iter_mut().for_each(|tag| *tag = None);
    Ok(Arc::new(Mutex::new(cursor)))
}

/// Destroy a sound sample, releasing all mixer buffers.
pub fn destroy_sound_sample(sample: &mut SoundSample) -> AudioResult<()> {
    if let Some(storage) = sample.storage.as_ref() {
        mixer_buffer::delete_buffers_from(storage, &sample.buffers)?;
    }
    sample.storage = None;
    sample.buffers.clear();
    sample.num_buffers = 0;
    sample.buffer_tags.clear();
    sample.callbacks = None;
    Ok(())
}

pub(in crate::sound) fn assert_sample_session(sample: &SoundSample) {
    assert!(
        sample.buffers.is_empty()
            || sample
                .storage
                .as_ref()
                .is_some_and(|storage| Arc::ptr_eq(storage, &session().mixer_buffers)),
        "sample belongs to a retired audio session"
    );
}

/// Attach opaque user data to a sample.
pub fn set_sound_sample_data(sample: &mut SoundSample, data: Box<dyn std::any::Any + Send>) {
    sample.data = Some(data);
}

/// Get a reference to the sample's opaque user data.
pub fn get_sound_sample_data(sample: &SoundSample) -> Option<&(dyn std::any::Any + Send)> {
    sample.data.as_deref()
}

/// Replace the callbacks on a sample.
pub fn set_sound_sample_callbacks(
    sample: &mut SoundSample,
    callbacks: Option<Box<dyn StreamCallbacks + Send>>,
) {
    sample.callbacks = callbacks;
}

/// Get a reference to the sample's decoder.
pub fn get_sound_sample_decoder(sample: &SoundSample) -> Option<&dyn Decoder> {
    sample.decoder.as_deref()
}

pub(super) fn start(sample: &Arc<Mutex<SoundSample>>) -> AudioResult<()> {
    let mut sample = sample.lock();
    let mut callbacks = sample.callbacks.take();
    let accepted = callbacks
        .as_mut()
        .is_none_or(|callback| callback.on_start_stream(&mut sample));
    sample.callbacks = callbacks;
    if accepted {
        Ok(())
    } else {
        Err(AudioError::EndOfStream)
    }
}

pub(super) fn check_generation(source: &SoundSource, generation: u64) -> AudioResult<()> {
    if source.generation == generation {
        Ok(())
    } else {
        Err(AudioError::EndOfStream)
    }
}

pub(super) fn prepare_source(sample: &Arc<Mutex<SoundSample>>, index: usize) -> AudioResult<u64> {
    let mut source = get_source(index)?;
    if source
        .sample
        .as_ref()
        .is_some_and(|active| Arc::ptr_eq(active, sample))
    {
        // Restarting this cursor must flush its output without retiring its decoder.
        source.sample = None;
    }
    drop(source);
    stop_stream(index)?;
    Ok(get_source(index)?.generation)
}

/// The sample a source is streaming, captured for a decoder pass.
///
/// A pass works on the source with its lock released in between, as the
/// stream can be stopped at any point. It therefore keeps only the sample's
/// identity and takes ownership again under the source lock, so a stop that
/// has returned has released the sample synchronously, as C's `StopStream`
/// does by serialising on the stream mutex.
pub(super) fn playing_stream_identity(source_index: usize) -> Option<Weak<Mutex<SoundSample>>> {
    let source = session().sources.get(source_index)?.lock_arc();
    if !source.stream_should_be_playing {
        return None;
    }
    source.sample.as_ref().map(Arc::downgrade)
}

/// The source's sample, if it is still the stream a pass captured. The pass's
/// `Weak` keeps the allocation, so its address cannot name a newer sample.
pub(super) fn current_stream(
    source: &SoundSource,
    stream: &Weak<Mutex<SoundSample>>,
) -> Option<Arc<Mutex<SoundSample>>> {
    let current = source.sample.as_ref()?;
    std::ptr::eq(Arc::as_ptr(current), stream.as_ptr()).then(|| Arc::clone(current))
}
