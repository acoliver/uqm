use super::tests::{cleanup, setup};
use super::MixerPump;
use crate::sound::mixer::{self, buffer, source};
use crate::sound::test_support::{ScaledOptions, ENGINE_TEST_LOCK};
use crate::sound::types::*;
use crate::sound::{control, music, sfx, stream};

struct Voice {
    handle: usize,
    buffer: usize,
    channel: usize,
    previous: usize,
    pump: Option<MixerPump>,
}

impl Voice {
    fn new(channel: usize, native: bool) -> AudioResult<Self> {
        let (handle, buffer) = setup(0x170202, 44100)?;
        source::mixer_source_stop(handle)?;
        let pcm: Vec<u8> = (0..128).flat_map(|_| 16000i16.to_le_bytes()).collect();
        buffer::mixer_buffer_data(
            buffer,
            0x170202,
            &pcm,
            44100,
            44100,
            mixer::MixerFormat::Stereo16,
        )?;
        source::mixer_set_buffer(handle, Some(buffer))?;
        let previous = stream::with_source(channel, |voice| {
            std::mem::replace(&mut voice.handle, handle)
        })
        .ok_or(AudioError::InvalidSource(channel))?;
        let pump = if native {
            let (controls, pump) = MixerPump::prepare(&[handle]);
            MixerPump::attach(&[handle], controls);
            source::mixer_source_rewind(handle)?;
            Some(pump)
        } else {
            None
        };
        source::mixer_source_play(handle)?;
        Ok(Self {
            handle,
            buffer,
            channel,
            previous,
            pump,
        })
    }

    fn assert_gain(&mut self, gain: f32) -> Result<(), mixer::MixerError> {
        let mut output = [0.0; 2];
        if let Some(pump) = self.pump.as_mut() {
            pump.fill(&mut output);
        } else {
            let mut raw = [0; 4];
            mixer::mixer_mix_channels(&mut raw)?;
            for (sample, bytes) in output.iter_mut().zip(raw.as_chunks::<2>().0) {
                *sample = f32::from(i16::from_le_bytes(*bytes)) / 32768.0;
            }
        }
        let expected = (16000.0 * (gain * mixer::MIX_GAIN_ADJ)) as i32 as f32 / 32768.0;
        assert_eq!(output, [expected; 2]);
        Ok(())
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        stream::with_source(self.channel, |voice| voice.handle = self.previous);
        let result = cleanup(self.handle, self.buffer);
        assert!(result.is_ok(), "voice cleanup failed: {result:?}");
    }
}

#[test]
fn music_volume_and_dialogue_fades_change_live_native_and_replay_pcm() {
    let _guard = ENGINE_TEST_LOCK.lock();
    let previous = music::current_music_volume();
    for native in [false, true] {
        let mut voice = Voice::new(MUSIC_SOURCE, native).unwrap();
        for volume in [MAX_VOLUME, 128, 0] {
            music::set_music_volume(volume);
            voice
                .assert_gain(volume as f32 / MAX_VOLUME as f32)
                .unwrap();
        }
        assert!(!music::fade_music(0, 64));
        voice.assert_gain(64.0 / MAX_VOLUME as f32).unwrap();
        assert!(music::fade_music(1, MAX_VOLUME));
        crate::sound::session::state().stream.fade.lock().start_time =
            stream::get_time_counter().wrapping_sub(1);
        stream::process_music_fade();
        assert_eq!(music::current_music_volume(), MAX_VOLUME, "native={native}");
        voice.assert_gain(1.0).unwrap();

        let _scales = ScaledOptions::set([0.5, 1.0, 1.0]);
        assert!(music::fade_music(1, 128));
        crate::sound::session::state().stream.fade.lock().start_time =
            stream::get_time_counter().wrapping_sub(1);
        stream::process_music_fade();
        voice.assert_gain(128.0 / MAX_VOLUME as f32 * 0.5).unwrap();
        music::set_music_volume(MAX_VOLUME);
        voice.assert_gain(0.5).unwrap();
    }
    music::set_music_volume(previous);
}

#[test]
fn sfx_and_speech_scales_change_live_native_and_replay_pcm() {
    let _guard = ENGINE_TEST_LOCK.lock();
    let effects = sfx::Effects::new();
    for native in [false, true] {
        for channel in FIRST_SFX_SOURCE..=SPEECH_SOURCE {
            if channel == MUSIC_SOURCE {
                continue;
            }
            let mut voice = Voice::new(channel, native).unwrap();
            for scale in [1.0, 0.5, 0.0] {
                let _scales = ScaledOptions::set([1.0, scale, scale]);
                if channel == SPEECH_SOURCE {
                    control::apply_speech_scale();
                } else {
                    effects.apply_scale();
                }
                voice.assert_gain(scale).unwrap();
            }
            if channel <= LAST_SFX_SOURCE {
                let scale = 128.0 / MAX_VOLUME as f32;
                let scaled = ScaledOptions::set([1.0, scale, 1.0]);
                effects.set_channel_volume(channel, 128, 0);
                voice.assert_gain(scale * scale).unwrap();
                drop(scaled);
                effects.set_channel_volume(channel, 128, 0);
                voice.assert_gain(scale).unwrap();
            }
        }
    }
}
