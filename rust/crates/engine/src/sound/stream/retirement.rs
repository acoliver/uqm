use std::sync::atomic::Ordering;

use super::{destroy_sound_sample, ENGINE, MIXER_OUTPUT, SOURCES};
use crate::sound::mixer::source as mixer_source;
use crate::sound::types::{AudioError, AudioResult, FadeState, SoundSource};
use crate::sound::{music, trackplayer};

/// Shut down the streaming decoder subsystem.
///
/// Signals the decoder thread to stop and joins it.
pub fn uninit_stream_decoder() -> AudioResult<()> {
    ENGINE.replay_mixer.lock().take();
    // Stop the output device first.
    let output_result = MIXER_OUTPUT.lock().take().map_or(Ok(()), |output| {
        output.stop().map_err(AudioError::DecoderError)
    });

    let handle = {
        let mut guard = ENGINE.decoder_thread.lock();
        guard.take()
    };

    let decoder_result = if let Some(handle) = handle {
        ENGINE.shutdown.store(true, Ordering::Release);
        ENGINE.wake.notify_one();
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
    let handles = std::mem::take(&mut *ENGINE.source_handles.lock());
    if handles.is_empty() {
        return Ok(());
    }
    // All audio callbacks and the decoder have stopped before these owners retire.
    music::plr_stop_current()?;
    trackplayer::stop_track()?;
    for source in SOURCES.iter() {
        let mut retired = std::mem::replace(&mut *source.lock(), SoundSource::new());
        if let Some(sample) = retired.sample.take() {
            destroy_sound_sample(&mut sample.lock())?;
        }
    }
    *ENGINE.fade.lock() = FadeState::new();
    mixer_source::mixer_delete_sources(&handles)?;
    Ok(())
}
