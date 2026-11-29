use super::*;
use crate::sound::mixer::{self, buffer, source};
use crate::sound::test_support::ENGINE_TEST_LOCK;

pub(super) fn setup(format: u32, rate: u32) -> Result<(usize, usize), mixer::MixerError> {
    mixer::mixer_init(
        44100,
        mixer::MixerFormat::Stereo16,
        mixer::MixerQuality::Medium,
        mixer::MixerFlags::None,
    )?;
    let handle = mixer::mixer_gen_sources(1)?[0];
    let buffer = mixer::mixer_gen_buffers(1)?[0];
    let pcm: Vec<u8> = (0..80i16)
        .flat_map(|i| (i * 379 - 14000).to_le_bytes())
        .collect();
    buffer::mixer_buffer_data(
        buffer,
        format,
        &pcm,
        rate,
        44100,
        mixer::MixerFormat::Stereo16,
    )?;
    source::mixer_set_buffer(handle, Some(buffer))?;
    source::mixer_source_f(handle, mixer::SourceProp::Gain, 0.5)?;
    source::mixer_source_play(handle)?;
    Ok((handle, buffer))
}

pub(super) fn cleanup(handle: usize, buffer: usize) -> Result<(), mixer::MixerError> {
    source::mixer_source_stop(handle)?;
    mixer::mixer_delete_sources(&[handle])?;
    mixer::mixer_delete_buffers(&[buffer])?;
    mixer::mixer_uninit()
}

#[test]
fn native_pcm_matches_replay_resampling_gain_and_completion_with_partitioned_callbacks() {
    let _guard = ENGINE_TEST_LOCK.lock();
    for format in [0x170101, 0x170102, 0x170202] {
        for rate in [11025, 22050, 44100, 48000] {
            let (handle, buffer) = setup(format, rate).unwrap();
            let mut raw = [0; 4096];
            mixer::mixer_mix_channels(&mut raw).unwrap();
            let expected: Vec<f32> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect();
            source::mixer_source_rewind(handle).unwrap();
            let (controls, mut pump) = MixerPump::prepare(&[handle]);
            MixerPump::attach(&[handle], controls);
            source::mixer_source_rewind(handle).unwrap();
            source::mixer_source_f(handle, mixer::SourceProp::Gain, 0.5).unwrap();
            source::mixer_source_play(handle).unwrap();
            let mut output = [0.0; 2048];
            pump.fill(&mut output[..3]);
            pump.fill(&mut output[3..57]);
            pump.fill(&mut output[57..]);
            assert_eq!(output.as_slice(), expected, "format={format:x} rate={rate}");
            let status = source::mixer_source_status(handle).unwrap();
            assert_eq!(status.processed, 1);
            assert_eq!(status.state, mixer::SourceState::Stopped);
            cleanup(handle, buffer).unwrap();
        }
    }
}

#[test]
fn native_output_does_not_acquire_engine_source_buffer_or_track_locks() {
    use std::sync::mpsc;
    use std::time::Duration;
    let _guard = ENGINE_TEST_LOCK.lock();
    let (handle, buffer_handle) = setup(0x170102, 44100).unwrap();
    let (controls, mut pump) = MixerPump::prepare(&[handle]);
    MixerPump::attach(&[handle], controls);
    source::mixer_source_rewind(handle).unwrap();
    source::mixer_source_play(handle).unwrap();
    let playback = crate::sound::session::state();
    let source = source::mixer_get_source(handle).unwrap();
    let buffer = buffer::mixer_get_buffer(buffer_handle).unwrap();
    let locks = (
        playback.mixer.lock(),
        playback.mixer_sources.lock(),
        playback.mixer_buffers.lock(),
        playback.track.lock(),
        source.lock(),
        buffer.lock(),
    );
    let (done, result) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut output = [0.0; 4];
        pump.fill(&mut output);
        done.send(output).unwrap();
    });
    let result = result.recv_timeout(Duration::from_secs(2));
    drop(locks);
    worker.join().unwrap();
    let output = result.expect("callback must not wait for engine locks");
    assert!(output.iter().any(|sample| *sample != 0.0));
    assert_eq!(
        source::mixer_source_status(handle).unwrap().processed,
        0,
        "a short device callback cannot complete the queued PCM"
    );
    cleanup(handle, buffer_handle).unwrap();
}

#[test]
fn canceled_native_pcm_cannot_complete_a_replacement_queue() {
    let _guard = ENGINE_TEST_LOCK.lock();
    for consume_old in [false, true] {
        let (handle, buffer) = setup(0x170102, 44100).unwrap();
        let (controls, mut pump) = MixerPump::prepare(&[handle]);
        MixerPump::attach(&[handle], controls);
        source::mixer_source_rewind(handle).unwrap();
        source::mixer_source_play(handle).unwrap();
        if consume_old {
            pump.fill(&mut [0.0; 2048]);
        }
        source::mixer_source_stop(handle).unwrap();
        source::mixer_set_buffer(handle, Some(buffer)).unwrap();
        source::mixer_source_play(handle).unwrap();
        pump.fill(&mut [0.0; 2]);
        let status = source::mixer_source_status(handle).unwrap();
        assert_eq!(
            status.processed, 0,
            "old callback acknowledgement must not retire new PCM"
        );
        assert_eq!(status.queued, 1);
        assert_eq!(status.state, mixer::SourceState::Playing);
        cleanup(handle, buffer).unwrap();
    }
}

#[test]
fn measure_active_mixer_callback_overruns_without_wall_clock_completion() {
    use std::time::{Duration, Instant};
    let _guard = ENGINE_TEST_LOCK.lock();
    let (handle, buffer) = setup(0x170202, 44100).unwrap();
    source::mixer_source_stop(handle).unwrap();
    buffer::mixer_buffer_data(
        buffer,
        0x170202,
        &vec![17; 44100 * 4],
        44100,
        44100,
        mixer::MixerFormat::Stereo16,
    )
    .unwrap();
    source::mixer_set_buffer(handle, Some(buffer)).unwrap();
    let (controls, mut pump) = MixerPump::prepare(&[handle]);
    MixerPump::attach(&[handle], controls);
    source::mixer_source_rewind(handle).unwrap();
    source::mixer_source_play(handle).unwrap();
    let mut elapsed = [Duration::ZERO; 64];
    let mut output = [0.0; 512];
    let budget = Duration::from_secs_f64(output.len() as f64 / 88200.0);
    for elapsed in &mut elapsed {
        let started = Instant::now();
        pump.fill(&mut output);
        *elapsed = started.elapsed();
        assert!(output.iter().all(|sample| *sample != 0.0));
    }
    elapsed.sort();
    let overruns = elapsed.iter().filter(|cost| **cost > budget).count();
    eprintln!(
        "U05 callback samples=512 calls=64 median_ns={} p95_ns={} overruns={} budget_ns={}",
        elapsed[32].as_nanos(),
        elapsed[60].as_nanos(),
        overruns,
        budget.as_nanos()
    );
    assert_eq!(
        source::mixer_source_status(handle).unwrap().processed,
        0,
        "measured wall time must not complete the remaining PCM"
    );
    cleanup(handle, buffer).unwrap();
}
