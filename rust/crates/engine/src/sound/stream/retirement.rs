use crate::sound::session::state as session;
use std::sync::atomic::Ordering;

use super::destroy_sound_sample;
use crate::sound::mixer::source as mixer_source;
use crate::sound::types::{AudioError, AudioResult, FadeState};
use crate::sound::{music, trackplayer};

/// Shut down the streaming decoder subsystem.
///
/// Signals the decoder thread to stop and joins it.
pub fn uninit_stream_decoder() -> AudioResult<()> {
    session().stream.replay_mixer.lock_arc().take();
    // Stop the output device first.
    let output_result = session()
        .stream
        .output
        .lock_arc()
        .take()
        .map_or(Ok(()), |output| {
            output.stop().map_err(AudioError::DecoderError)
        });

    let handle = {
        let mut guard = session().stream.decoder_thread.lock_arc();
        guard.take()
    };

    let decoder_result = if let Some(handle) = handle {
        session().stream.shutdown.store(true, Ordering::Release);
        session().stream.wake.notify_one();
        if handle.join() {
            Ok(())
        } else {
            Err(AudioError::DecoderError("decoder worker panicked".into()))
        }
    } else {
        Ok(())
    };

    let sources_result = retire_decoder_sources();
    output_result.and(decoder_result).and(sources_result)
}

fn retire_decoder_sources() -> AudioResult<()> {
    let handles = std::mem::take(&mut *session().stream.source_handles.lock_arc());
    if handles.is_empty() {
        return Ok(());
    }
    // All audio callbacks and the decoder have stopped before these owners retire.
    music::plr_stop_current()?;
    trackplayer::stop_track()?;
    for source in session().sources.iter() {
        let mut retired = std::mem::take(&mut *source.lock());
        mixer_source::mixer_source_stop(retired.handle)?;
        if let Some(mut cursor) = retired.spare_stream.take() {
            destroy_sound_sample(&mut cursor)?;
        }
        if let Some(mut effect) = retired.effect.take() {
            destroy_sound_sample(&mut effect)?;
        }
        if let Some(sample) = retired.sample.take() {
            destroy_sound_sample(&mut sample.lock())?;
        }
    }
    *session().stream.fade.lock_arc() = FadeState::new();
    mixer_source::mixer_delete_sources(&handles)?;
    Ok(())
}
