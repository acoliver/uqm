use super::audio_init::init_audio;
use super::{mixer, stream};
use parking_lot::Mutex;
use std::sync::Arc;

#[test]
fn session_shutdown_retires_playback_and_old_assets_cannot_delete_new_buffers(
) -> super::types::AudioResult<()> {
    const CHILD: &str = "UQM_AUDIO_SESSION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sound::session_tests::session_shutdown_retires_playback_and_old_assets_cannot_delete_new_buffers",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return Ok(());
    }
    crate::host::install_test(true);
    let mut first = init_audio(crate::host::platform()).unwrap();
    let retired = Arc::downgrade(&super::session::state());
    let sample = Arc::new(Mutex::new(
        stream::create_sound_sample(None, 1, None).unwrap(),
    ));
    let first_buffer = sample.lock().buffers[0];
    let retained_source = super::types::MusicRef::silent(1.0);
    super::music::plr_play_song(&retained_source, false, 0).unwrap();
    let first_voice = stream::with_source(super::types::MUSIC_SOURCE, |source| {
        Arc::downgrade(source.sample.as_ref().unwrap())
    })
    .unwrap();
    first.finish().unwrap();
    assert!(
        retired.upgrade().is_none(),
        "assets do not retain workers or playback state"
    );
    first.finish().unwrap();
    assert!(
        first_voice.upgrade().is_none(),
        "a retained source does not retain its retired voice"
    );

    let mut second = init_audio(crate::host::platform()).unwrap();
    let mut live = stream::create_sound_sample(None, 1, None).unwrap();
    let second_buffer = live.buffers[0];
    assert_eq!(
        first_buffer, second_buffer,
        "buffer indices are local to each session"
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            stream::play_stream(
                sample.clone(),
                super::types::MUSIC_SOURCE,
                false,
                false,
                true,
            )
        }))
        .is_err(),
        "a stale stream cannot bind replacement-session buffers"
    );
    let replacement_buffer = mixer::buffer::mixer_get_buffer(second_buffer).unwrap();
    stream::destroy_sound_sample(&mut sample.lock()).unwrap();
    stream::destroy_sound_sample(&mut sample.lock()).unwrap();
    drop(sample);
    assert!(mixer::mixer_is_buffer(second_buffer));
    assert!(Arc::ptr_eq(
        &replacement_buffer,
        &mixer::buffer::mixer_get_buffer(second_buffer).unwrap()
    ));
    stream::destroy_sound_sample(&mut live).unwrap();
    let effect =
        super::sample::DecodedSample::new(vec![0; 128], 44100, super::AudioFormat::Mono16, 0.0);
    for channel in [0, 1] {
        second
            .effects()
            .play_sample(
                channel,
                &effect,
                super::types::SoundPosition::non_positional(),
                0,
                0,
            )
            .unwrap();
    }
    let cursors: Vec<_> = [0, 1]
        .map(|channel| {
            stream::with_source(channel, |source| source.effect.as_ref().unwrap().buffers[0])
                .unwrap()
        })
        .into();
    assert_ne!(
        cursors[0], cursors[1],
        "each play has an independent queue cursor"
    );
    super::sfx::stop_channel(0, 0).unwrap();
    assert!(
        super::sfx::channel_playing(1),
        "stopping one voice leaves the other playing"
    );
    second
        .effects()
        .play_sample(
            0,
            &effect,
            super::types::SoundPosition::non_positional(),
            0,
            0,
        )
        .unwrap();
    assert_eq!(
        stream::with_source(0, |source| source.effect.as_ref().unwrap().buffers[0]).unwrap(),
        cursors[0],
        "a channel reuses its session-owned buffer"
    );
    drop(effect);
    assert!(
        super::sfx::channel_playing(0),
        "the voice retains its PCM after the asset drops"
    );
    super::music::plr_play_song(&retained_source, false, 0).unwrap();
    super::music::snd_play_speech(&retained_source).unwrap();
    let music = stream::with_source(super::types::MUSIC_SOURCE, |source| source.sample.clone())
        .unwrap()
        .unwrap();
    let speech = stream::with_source(super::types::SPEECH_SOURCE, |source| source.sample.clone())
        .unwrap()
        .unwrap();
    assert!(
        !Arc::ptr_eq(&music, &speech),
        "a stream source opens independent per-play cursors"
    );
    drop((music, speech));
    super::music::plr_stop(&retained_source).unwrap();
    assert!(stream::playing_stream(super::types::SPEECH_SOURCE));
    super::music::snd_stop_speech().unwrap();
    assert_retried_session_plays_to_completion(&second)?;
    second.finish().unwrap();
    Ok(())
}

fn assert_retried_session_plays_to_completion(
    session: &super::audio_init::AudioSession,
) -> super::types::AudioResult<()> {
    let pcm = (0..8).flat_map(|_| 16000i16.to_le_bytes()).collect();
    let sample = super::sample::DecodedSample::new(pcm, 44100, super::AudioFormat::Stereo16, 0.0);
    session.effects().set_volume(super::types::MAX_VOLUME);
    session
        .effects()
        .set_channel_volume(0, super::types::MAX_VOLUME, 0);
    session.effects().play_sample(
        0,
        &sample,
        super::types::SoundPosition::non_positional(),
        0,
        0,
    )?;
    assert!(super::sfx::channel_playing(0));
    drop(sample);

    let mut output = [0; 20];
    mixer::mixer_mix_channels(&mut output)?;
    let expected = (16000.0 * mixer::MIX_GAIN_ADJ) as i16;
    let expected: Vec<_> = (0..8).flat_map(|_| expected.to_le_bytes()).collect();
    assert_eq!(&output[..16], expected);
    assert_eq!(&output[16..], &[0; 4]);
    assert!(!super::sfx::channel_playing(0));
    Ok(())
}
