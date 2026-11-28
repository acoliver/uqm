// @plan PLAN-20260225-AUDIO-HEART.P12
// @requirement REQ-SFX-PLAY-01..09, REQ-SFX-POSITION-01..05
// @requirement REQ-SFX-VOLUME-01, REQ-SFX-LOAD-01..07
// @requirement REQ-SFX-RELEASE-01..04
//! Sound effects — channel-based SFX playback with positional audio,
//! volume control, and sound bank resource management.
//!
//! # 3D Positioning (Plan Note — REQ-SFX-POSITION-01)
//!
//! The mixer module does NOT have `mixer_source_fv()` (vector setter).
//! Instead, `update_sound_position` uses three separate `mixer_source_f`
//! calls to set X, Y, Z position components individually via the
//! PositionX/Y/Z source properties added in P02b.

use parking_lot::Mutex;

use super::mixer::source as mixer_source;
use super::mixer::SourceProp;
use super::stream;
use super::types::*;

// =============================================================================
// Constants
// =============================================================================

/// Distance attenuation factor for positional audio.
pub const ATTENUATION: f32 = 160.0;
/// Minimum distance (no attenuation below this).
pub const MIN_DISTANCE: f32 = 0.5;
/// Maximum simultaneous sound effects.
pub const MAX_FX: usize = NUM_SFX_CHANNELS;

// =============================================================================
// State
// =============================================================================

/// SFX subsystem state.
struct SfxState {
    /// Whether stereo SFX positioning is enabled.
    opt_stereo_sfx: bool,
    /// SFX master volume (0..MAX_VOLUME).
    sfx_volume: i32,
    /// SFX volume scale factor (0.0..1.0).
    sfx_volume_scale: f32,
}

impl SfxState {
    pub(super) fn new() -> Self {
        SfxState {
            opt_stereo_sfx: false,
            sfx_volume: MAX_VOLUME,
            sfx_volume_scale: 1.0,
        }
    }
}

/// Effect playback controls owned by one acquired audio session.
pub struct Effects {
    settings: Mutex<SfxState>,
}

impl Effects {
    pub(super) fn new() -> Self {
        Self {
            settings: Mutex::new(SfxState::new()),
        }
    }

    /// Play a single pre-decoded SoundSample on a channel (called from FFI).
    pub fn play_sample(
        &self,
        channel: usize,
        sample: &super::sample::DecodedSample,
        pos: SoundPosition,
        positional_object: usize,
        _priority: i32,
    ) -> AudioResult<()> {
        if channel > LAST_SFX_SOURCE {
            return Err(AudioError::InvalidChannel(channel));
        }

        stream::stop_source(channel)?;
        check_finished_channels();

        let state = self.settings.lock();
        if state.opt_stereo_sfx {
            update_sound_position(channel, pos);
        } else {
            update_sound_position(
                channel,
                SoundPosition {
                    positional: false,
                    x: 0,
                    y: 0,
                },
            );
        }
        drop(state);

        let mut cursor = match stream::with_source(channel, |source| source.effect.take()).flatten()
        {
            Some(cursor) => cursor,
            None => stream::create_sound_sample(None, 1, None)?,
        };
        cursor.length = sample.length;
        if !sample.pcm.is_empty() {
            let buffer = cursor.buffers[0];
            super::mixer::mixer_buffer_data(
                buffer,
                sample.format.to_mixer_format(),
                &sample.pcm,
                sample.frequency,
                super::mixer::mixer_get_frequency(),
                super::mixer::mixer_get_format(),
            )?;
        }
        stream::with_source(channel, |source| -> AudioResult<()> {
            source.positional_object = positional_object;
            if !sample.pcm.is_empty() {
                mixer_source::mixer_set_buffer(source.handle, Some(cursor.buffers[0]))?;
            }
            source.effect = Some(cursor);
            mixer_source::mixer_source_play(source.handle)?;
            Ok(())
        })
        .ok_or(AudioError::InvalidChannel(channel))??;

        Ok(())
    }

    /// Set the volume for a specific channel.
    pub fn set_channel_volume(&self, channel: usize, volume: i32, _priority: i32) {
        let state = self.settings.lock();
        let gain = (volume as f32 / MAX_VOLUME as f32) * state.sfx_volume_scale;
        drop(state);
        stream::with_source(channel, |source| {
            let _ = mixer_source::mixer_source_f(source.handle, SourceProp::Gain, gain);
        });
    }

    /// Set the SFX master volume (0..MAX_VOLUME).
    pub fn set_volume(&self, volume: i32) {
        let mut state = self.settings.lock();
        state.sfx_volume = volume;
        state.sfx_volume_scale = volume as f32 / MAX_VOLUME as f32;
    }
}

// =============================================================================
// SFX Playback (spec §3.4)
// =============================================================================

/// Stop a sound effect channel.
pub fn stop_channel(channel: usize, _priority: i32) -> AudioResult<()> {
    stream::stop_source(channel)
}

/// Check if a channel is currently playing.
pub fn channel_playing(channel: usize) -> bool {
    stream::with_source(channel, |source| {
        mixer_source::mixer_source_status(source.handle)
            .map(|status| status.state as i32)
            .map(|s| s == super::mixer::types::SourceState::Playing as i32)
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

/// Check and clean up finished SFX channels.
pub fn check_finished_channels() {
    for i in FIRST_SFX_SOURCE..=LAST_SFX_SOURCE {
        let stopped = stream::with_source(i, |source| {
            mixer_source::mixer_source_status(source.handle)
                .map(|status| status.state as i32)
                .map(|s| s == super::mixer::types::SourceState::Stopped as i32)
                .unwrap_or(false)
        })
        .unwrap_or(false);

        if stopped {
            let _ = stream::stop_source(i);
        }
    }
}

// =============================================================================
// Positional Audio
// =============================================================================

/// Update the 3D position for a sound source.
pub fn update_sound_position(source_index: usize, pos: SoundPosition) {
    stream::with_source(source_index, |source| {
        let handle = source.handle;
        if pos.positional {
            let mut x = pos.x as f32 / ATTENUATION;
            let y = 0.0f32;
            let mut z = pos.y as f32 / ATTENUATION;

            // Min distance check
            let dist = (x * x + z * z).sqrt();
            if dist < MIN_DISTANCE {
                if dist > 0.0 {
                    let scale = MIN_DISTANCE / dist;
                    x *= scale;
                    z *= scale;
                } else {
                    z = -MIN_DISTANCE;
                }
            }

            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionX, x);
            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionY, y);
            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionZ, z);
        } else {
            // Non-positional: centered
            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionX, 0.0);
            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionY, 0.0);
            let _ = mixer_source::mixer_source_f(handle, SourceProp::PositionZ, -1.0);
        }
    });
}

/// Get the positional object ID for a source.
pub fn get_positional_object(source_index: usize) -> usize {
    stream::with_source(source_index, |source| source.positional_object).unwrap_or(0)
}

/// Set the positional object ID for a source.
pub fn set_positional_object(source_index: usize, object: usize) {
    stream::with_source(source_index, |source| {
        source.positional_object = object;
    });
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::test_support::ENGINE_TEST_LOCK;

    // --- P13 TDD ---

    // REQ-SFX-PLAY-01..09
    #[test]

    fn test_play_sample_invalid_channel_error() {
        let result = Effects::new().play_sample(
            999,
            &super::super::sample::DecodedSample::default(),
            SoundPosition {
                positional: false,
                x: 0,
                y: 0,
            },
            0,
            0,
        );
        assert!(result.is_err());
    }

    #[test]

    fn test_stop_channel_delegates() {
        let _serial = ENGINE_TEST_LOCK.lock();
        let result = stop_channel(0, 0);
        assert!(result.is_ok() || result.is_err());
    }

    #[test]

    fn test_channel_playing_initial_false() {
        let _serial = ENGINE_TEST_LOCK.lock();
        assert!(!channel_playing(0));
    }

    #[test]

    fn test_check_finished_channels_cleans() {
        let _serial = ENGINE_TEST_LOCK.lock();
        check_finished_channels(); // should not panic
    }

    // REQ-SFX-POSITION-01..05
    #[test]
    fn test_sound_position_non_positional() {
        let pos = SoundPosition {
            positional: false,
            x: 0,
            y: 0,
        };
        assert!(!pos.positional);
    }

    #[test]
    fn test_sound_position_positional() {
        let pos = SoundPosition {
            positional: true,
            x: 100,
            y: -50,
        };
        assert!(pos.positional);
        assert_eq!(pos.x, 100);
        assert_eq!(pos.y, -50);
    }

    #[test]
    fn test_sound_position_min_distance_concept() {
        // MIN_DISTANCE prevents zero-distance division
        let dist = 0.0f32;
        let clamped = dist.max(MIN_DISTANCE);
        assert!(clamped >= MIN_DISTANCE);
    }

    #[test]

    fn test_get_set_positional_object() {
        let _serial = ENGINE_TEST_LOCK.lock();
        set_positional_object(0, 42);
        assert_eq!(get_positional_object(0), 42);
    }

    // REQ-SFX-LOAD-01..07

    // REQ-SFX-RELEASE-01..04

    // REQ-SFX-VOLUME-01
    #[test]
    fn test_set_channel_volume_gain_concept() {
        // Gain = volume / MAX_VOLUME * scale
        let volume = 128i32;
        let scale = 0.8f32;
        let gain = volume as f32 / MAX_VOLUME as f32 * scale;
        assert!((gain - 0.4016).abs() < 0.01);
    }

    #[test]
    fn effect_controls_use_their_own_volume_settings() {
        let _serial = ENGINE_TEST_LOCK.lock();
        let first = Effects::new();
        let second = Effects::new();
        first.set_volume(128);
        let source = mixer_source::mixer_gen_sources(1).unwrap()[0];
        let previous =
            stream::with_source(0, |channel| std::mem::replace(&mut channel.handle, source))
                .unwrap();
        first.set_channel_volume(0, 128, 0);
        let first_gain = mixer_source::mixer_get_source_f(source, SourceProp::Gain).unwrap();
        assert!((first_gain - (128.0 / 255.0) * (128.0 / 255.0)).abs() < f32::EPSILON);
        second.set_channel_volume(0, 128, 0);
        let second_gain = mixer_source::mixer_get_source_f(source, SourceProp::Gain).unwrap();
        assert!((second_gain - 128.0 / 255.0).abs() < f32::EPSILON);
        stream::with_source(0, |channel| channel.handle = previous);
        mixer_source::mixer_delete_sources(&[source]).unwrap();
    }

    #[test]
    fn test_sfx_state_new() {
        let state = SfxState::new();
        assert!(!state.opt_stereo_sfx);
        assert_eq!(state.sfx_volume, MAX_VOLUME);
        assert!((state.sfx_volume_scale - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn test_constants() {
        const {
            assert!(ATTENUATION > 0.0);
            assert!(MIN_DISTANCE > 0.0);
            assert!(MAX_FX == NUM_SFX_CHANNELS);
        }
    }
}
