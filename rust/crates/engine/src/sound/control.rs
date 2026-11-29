// @plan PLAN-20260225-AUDIO-HEART.P15
// @requirement REQ-VOLUME-INIT-01..05, REQ-VOLUME-CONTROL-01..05
// @requirement REQ-VOLUME-SOURCE-01..04, REQ-VOLUME-QUERY-01..03
//! Audio control — initialization, volume management, source lifecycle,
//! and global playback queries.
//!
//! Provides per-category volume control (SFX, speech), source stop/clean operations, and
//! `sound_playing`/`wait_for_sound_end` for synchronization.

use std::time::Duration;

use super::mixer::source as mixer_source;
use super::mixer::SourceProp;
use super::sfx;
use super::stream;
use super::types::*;

// =============================================================================
// Source Management
// =============================================================================

/// Stop a sound source by index.
pub fn stop_source(source_index: usize) -> AudioResult<()> {
    if source_index >= NUM_SOUNDSOURCES {
        return Err(AudioError::InvalidChannel(source_index));
    }
    stream::stop_source(source_index)?;
    clean_source(source_index)?;
    Ok(())
}

/// Clean up a stopped source (unqueue buffers, rewind).
pub fn clean_source(source_index: usize) -> AudioResult<()> {
    if source_index >= NUM_SOUNDSOURCES {
        return Err(AudioError::InvalidChannel(source_index));
    }
    stream::with_source(source_index, |source| {
        source.positional_object = 0;
        let handle = source.handle;

        // Unqueue processed buffers
        let processed = mixer_source::mixer_source_status(handle)
            .map(|status| status.processed as i32)
            .unwrap_or(0) as u32;
        if processed > 0 {
            let _ = mixer_source::mixer_source_unqueue_buffers(handle, processed);
        }

        let _ = mixer_source::mixer_source_rewind(handle);
    });
    Ok(())
}

/// Stop all SFX sources.
pub fn stop_sound() {
    for i in FIRST_SFX_SOURCE..=LAST_SFX_SOURCE {
        let _ = stop_source(i);
    }
}

// =============================================================================
// Volume Control
// =============================================================================

/// Set the SFX volume and apply gain to all SFX sources.
pub fn set_sfx_volume(volume: i32) {
    let scale = volume as f32 / MAX_VOLUME as f32;

    for i in FIRST_SFX_SOURCE..=LAST_SFX_SOURCE {
        stream::with_source(i, |source| {
            let _ = mixer_source::mixer_source_f(source.handle, SourceProp::Gain, scale);
        });
    }
}

/// Set the speech volume and apply gain to the speech source.
pub fn set_speech_volume(volume: i32) {
    let scale = volume as f32 / MAX_VOLUME as f32;

    stream::with_source(SPEECH_SOURCE, |source| {
        let _ = mixer_source::mixer_source_f(source.handle, SourceProp::Gain, scale);
    });
}

// =============================================================================
// Queries
// =============================================================================

/// Check if any sound is currently playing.
pub fn sound_playing() -> bool {
    for i in 0..NUM_SOUNDSOURCES {
        let playing = stream::with_source(i, |source| {
            if source.sample.is_some() {
                if let Some(ref sample_arc) = source.sample {
                    let sample = sample_arc.lock();
                    if sample.decoder.is_some() {
                        // Streaming source: check flag to avoid deadlock
                        return source.stream_should_be_playing;
                    }
                }
                // Non-streaming: query mixer
                mixer_source::mixer_source_status(source.handle)
                    .map(|status| status.state as i32)
                    .map(|s| s == 0x1012) // Playing
                    .unwrap_or(false)
            } else {
                false
            }
        })
        .unwrap_or(false);

        if playing {
            return true;
        }
    }
    false
}

/// Block until sound playback finishes.
///
/// `channel`: `None` = wait for all sources, `Some(ch)` = specific channel.
pub fn wait_for_sound_end(channel: Option<usize>) {
    loop {
        if crate::sound::types::quit_posted() {
            break;
        }

        let still_playing = match channel {
            None => sound_playing(),
            Some(ch) => sfx::channel_playing(ch),
        };

        if !still_playing {
            break;
        }

        if crate::host::is_replay() {
            crate::threading::pacing::linked::replay_sleep_for(840 / 100);
        } else {
            crate::host::sleep(Duration::from_millis(10));
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::test_support::ENGINE_TEST_LOCK;

    // --- P16 TDD ---

    #[test]

    fn test_stop_source_invalid_index_error() {
        let result = stop_source(999);
        assert!(result.is_err());
    }

    #[test]

    fn test_clean_source_invalid_index_error() {
        let result = clean_source(999);
        assert!(result.is_err());
    }

    #[test]

    fn test_stop_sound_all_sfx_channels() {
        let _serial = ENGINE_TEST_LOCK.lock();
        stop_sound(); // should not panic
    }

    fn assert_category_volume(
        channels: std::ops::RangeInclusive<usize>,
        set_volume: fn(i32),
        volume: i32,
    ) -> AudioResult<()> {
        let handles = mixer_source::mixer_gen_sources(NUM_SOUNDSOURCES as u32)?;
        let previous: Vec<_> = handles
            .iter()
            .enumerate()
            .map(|(channel, &handle)| {
                stream::with_source(channel, |source| {
                    std::mem::replace(&mut source.handle, handle)
                })
                .ok_or(AudioError::InvalidSource(channel))
            })
            .collect::<AudioResult<_>>()?;
        set_volume(volume);
        for (channel, &handle) in handles.iter().enumerate() {
            let expected = if channels.contains(&channel) {
                volume as f32 / MAX_VOLUME as f32
            } else {
                1.0
            };
            let gain = mixer_source::mixer_get_source_f(handle, SourceProp::Gain)?;
            assert!((gain - expected).abs() < f32::EPSILON, "channel={channel}");
            stream::with_source(channel, |source| source.handle = previous[channel]);
        }
        mixer_source::mixer_delete_sources(&handles)?;
        Ok(())
    }

    #[test]
    fn test_set_sfx_volume_all_channels() -> AudioResult<()> {
        let _serial = ENGINE_TEST_LOCK.lock();
        assert_category_volume(FIRST_SFX_SOURCE..=LAST_SFX_SOURCE, set_sfx_volume, 128)
    }

    #[test]
    fn test_set_speech_volume_speech_source() -> AudioResult<()> {
        let _serial = ENGINE_TEST_LOCK.lock();
        assert_category_volume(SPEECH_SOURCE..=SPEECH_SOURCE, set_speech_volume, 200)
    }

    #[test]

    fn test_sound_playing_false_when_idle() {
        let _serial = ENGINE_TEST_LOCK.lock();
        assert!(!sound_playing());
    }

    #[test]

    fn test_wait_for_sound_end_returns_when_not_playing() {
        let _serial = ENGINE_TEST_LOCK.lock();
        wait_for_sound_end(None); // should return immediately
    }
}
