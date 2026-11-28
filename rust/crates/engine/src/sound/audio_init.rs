//! Audio subsystem bring-up and tear-down: the Rust mixer and the stream
//! decoder thread owned by the audio heart.

use std::sync::Arc;

use crate::sound::heart_ffi::{set_music_volume, set_sfx_volume, set_speech_volume};
use crate::sound::mixer::{mixer_init, mixer_uninit, MixerFlags, MixerFormat, MixerQuality};
use crate::sound::volume_globals::sound_options;

const MIXER_FREQUENCY: u32 = 44100;

/// Start the mixer at 44.1 kHz, 16-bit stereo, medium quality.
fn start_mixer() -> bool {
    let log = crate::logging::diagnostic;
    // The log keeps the C encoding: MIX_FORMAT_MAKE(2, 2) and quality 1.
    log(&format!(
        "RUST_MIXER_INIT: freq={MIXER_FREQUENCY} format=0x202 quality=1 flags=0"
    ));
    log(&format!(
        "RUST_MIXER_INIT: decoded format={:?}",
        MixerFormat::Stereo16
    ));
    match mixer_init(
        MIXER_FREQUENCY,
        MixerFormat::Stereo16,
        MixerQuality::Medium,
        MixerFlags::None,
    ) {
        Ok(()) => {
            log("RUST_MIXER_INIT: success");
            true
        }
        Err(error) => {
            log(&format!("RUST_MIXER_INIT: failed {error:?}"));
            false
        }
    }
}

/// Owns both audio backends, decoder work, voices and the mixer's storage.
pub struct AudioSession {
    state: Option<Arc<super::session::Playback>>,
    platform: &'static dyn crate::host::Platform,
}

/// Acquires an isolated playback session. Failed admission retires its acquired prefix.
pub fn init_audio(
    platform: &'static dyn crate::host::Platform,
) -> Result<AudioSession, super::types::AudioError> {
    let state = Arc::new(super::session::Playback::new());
    super::session::install(&state);
    let owner = AudioSession {
        state: Some(state),
        platform,
    };
    log::info!("initAudio: Using Rust mixer backend");
    if !start_mixer() {
        return Err(super::types::AudioError::NotInitialized);
    }
    super::stream::init_stream_decoder(platform)?;
    let options = sound_options();
    set_sfx_volume(options.sfx_scale);
    set_speech_volume(options.speech_scale);
    set_music_volume(options.music_volume);
    Ok(owner)
}

impl AudioSession {
    pub fn effects(&self) -> &super::sfx::Effects {
        &self
            .state
            .as_ref()
            .unwrap_or_else(|| panic!("effect playback outside its acquired session"))
            .sfx
    }

    pub fn finish(&mut self) -> Result<(), super::types::AudioError> {
        if self.state.is_none() {
            return Ok(());
        }
        crate::video::legacy::stop_player();
        let decoder = super::stream::uninit_stream_decoder();
        let clips = self
            .platform
            .audio()
            .shutdown()
            .map_err(super::types::AudioError::DecoderError);
        let mixer = mixer_uninit().map_err(super::types::AudioError::from);
        self.state = None;
        decoder.and(clips).and(mixer)
    }
}

impl Drop for AudioSession {
    fn drop(&mut self) {
        if let Err(error) = self.finish() {
            eprintln!("Audio session finalization failed: {error}");
        }
    }
}
