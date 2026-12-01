//! The player's category scales, admitted at startup and changed through the
//! settings boundary, reach each voice's live mixer gain the way C applies them:
//! uqm.c copies the option scales before `initAudio`, whose `SetSFXVolume`,
//! `SetSpeechVolume` and `SetMusicVolume (musicVolume)` install them;
//! setupmenu.c `SetGlobalOptions` stores the new scales and reapplies music and
//! speech; music.c `SetMusicVolume` and sfx.c `SetChannelVolume` multiply the
//! requested volume by `musicVolumeScale` and `sfxVolumeScale`.

use super::audio_init::{init_audio, AudioSession};
use super::mixer::{self, SourceProp};
use super::types::*;
use super::volume_globals::update_sound_options;
use super::{heart_ffi, music, stream};
use crate::configuration::runtime::RuntimeSettings;
use crate::graphics::context::LoadedContext;
use crate::graphics::renderer::Renderer;
use crate::graphics::state::VideoMode;

const CHILD: &str = "UQM_SETTINGS_GAIN_CHILD";
const TOLERANCE: f32 = 1e-6;
/// The volume `PlaySoundEffect` requests for every effect (settings.c).
const EFFECT_VOLUME: i32 = MAX_VOLUME >> 1;
const DUCKED_VOLUME: i32 = 80;

fn in_child(test: &str, body: impl FnOnce() -> AudioResult<()>) {
    if std::env::var_os(CHILD).is_none() {
        let executable = std::env::current_exe()
            .unwrap_or_else(|error| panic!("test executable unavailable: {error}"));
        let status = std::process::Command::new(executable)
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .status()
            .unwrap_or_else(|error| panic!("child test did not start: {error}"));
        assert!(status.success(), "{test} failed in its child process");
        return;
    }
    body().unwrap_or_else(|error| panic!("audio fixture failed: {error:?}"));
}

/// Admit the scales the way `mainloop::startup::apply_options` copies the
/// parsed command-line and configuration values, then acquire the session.
fn admitted(renderer: &Renderer, [music, sfx, speech]: [f32; 3]) -> AudioResult<AudioSession> {
    crate::host::install_test(true);
    renderer.init_headless(VideoMode::default());
    update_sound_options(|options| {
        options.music_scale = music;
        options.sfx_scale = sfx;
        options.speech_scale = speech;
    });
    init_audio(crate::host::platform())
}

/// Apply new scales the way the setup menu does when it returns.
fn apply_scales(renderer: &Renderer, scales: [f32; 3]) {
    let context = LoadedContext::create(renderer, c"settings gain fixture");
    RuntimeSettings::apply(&context.lease(), None, Some(scales));
}

fn ratio(volume: i32) -> f32 {
    volume as f32 / MAX_VOLUME as f32
}

/// Every live gain that differs from C, so one run characterizes them all.
#[derive(Default)]
struct Mismatches(Vec<String>);

impl Mismatches {
    fn check(&mut self, case: &str, channel: usize, expected: f32) -> AudioResult<()> {
        let handle = stream::with_source(channel, |source| source.handle)
            .ok_or(AudioError::InvalidSource(channel))?;
        let gain = mixer::mixer_get_source_f(handle, SourceProp::Gain)?;
        if (gain - expected).abs() >= TOLERANCE {
            self.0.push(format!(
                "{case}: channel {channel} gain {gain}, C {expected}"
            ));
        }
        Ok(())
    }

    fn assert_none(self) {
        assert!(self.0.is_empty(), "\n{}", self.0.join("\n"));
    }
}

#[test]
fn startup_scales_reach_the_live_music_effect_and_speech_gains() {
    in_child(
        "sound::settings_gain_tests::startup_scales_reach_the_live_music_effect_and_speech_gains",
        || {
            let renderer = Renderer::new();
            let mut audio = admitted(&renderer, [0.5, 0.5, 0.2])?;
            let mut mismatches = Mismatches::default();
            mismatches.check("startup music", MUSIC_SOURCE, ratio(NORMAL_VOLUME) * 0.5)?;
            for channel in FIRST_SFX_SOURCE..=LAST_SFX_SOURCE {
                mismatches.check("startup effects", channel, 0.5)?;
            }
            mismatches.check("startup speech", SPEECH_SOURCE, 0.2)?;
            heart_ffi::set_channel_volume(0, EFFECT_VOLUME, 0);
            mismatches.check("effect played after startup", 0, ratio(EFFECT_VOLUME) * 0.5)?;
            audio.finish()?;
            mismatches.assert_none();
            Ok(())
        },
    );
}

#[test]
fn settings_changes_reach_playing_music_later_effects_and_speech() {
    in_child(
        "sound::settings_gain_tests::settings_changes_reach_playing_music_later_effects_and_speech",
        || {
            let renderer = Renderer::new();
            let mut audio = admitted(&renderer, [1.0; 3])?;
            let mut mismatches = Mismatches::default();
            let track = MusicRef::silent(1.0);
            music::plr_play_song(&track, true, 0)?;
            assert!(stream::playing_stream(MUSIC_SOURCE), "music plays");
            assert!(!music::fade_music(0, DUCKED_VOLUME));
            heart_ffi::set_channel_volume(0, EFFECT_VOLUME, 0);

            apply_scales(&renderer, [0.5, 0.5, 0.5]);
            mismatches.check("ducked music", MUSIC_SOURCE, ratio(DUCKED_VOLUME) * 0.5)?;
            assert!(!music::fade_music(0, NORMAL_VOLUME));
            mismatches.check("restored music", MUSIC_SOURCE, ratio(NORMAL_VOLUME) * 0.5)?;
            mismatches.check("effect already playing", 0, ratio(EFFECT_VOLUME))?;
            heart_ffi::set_channel_volume(1, EFFECT_VOLUME, 0);
            mismatches.check("next effect", 1, ratio(EFFECT_VOLUME) * 0.5)?;
            mismatches.check("speech", SPEECH_SOURCE, 0.5)?;

            apply_scales(&renderer, [1.0, 1.0, 0.2]);
            mismatches.check("unit music", MUSIC_SOURCE, ratio(NORMAL_VOLUME))?;
            mismatches.check("exact speech", SPEECH_SOURCE, 0.2)?;
            music::plr_stop(&track)?;
            audio.finish()?;
            mismatches.assert_none();
            Ok(())
        },
    );
}
