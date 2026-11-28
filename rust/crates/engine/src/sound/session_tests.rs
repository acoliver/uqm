use super::audio_init::init_audio;
use super::{mixer, stream};
use parking_lot::Mutex;
use std::sync::Arc;

#[test]
fn session_shutdown_retires_playback_and_old_assets_cannot_delete_new_buffers() {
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
        return;
    }
    crate::host::install_test(true);
    let mut first = init_audio(crate::host::platform()).unwrap();
    let retired = Arc::downgrade(&super::session::state());
    let sample = Arc::new(Mutex::new(
        stream::create_sound_sample(None, 1, None).unwrap(),
    ));
    let first_buffer = sample.lock().buffers[0];
    first.finish().unwrap();
    assert!(
        retired.upgrade().is_none(),
        "assets do not retain workers or playback state"
    );
    first.finish().unwrap();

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
    stream::destroy_sound_sample(&mut sample.lock()).unwrap();
    assert!(mixer::mixer_is_buffer(second_buffer));
    stream::destroy_sound_sample(&mut live).unwrap();
    let effect =
        super::sample::DecodedSample::new(vec![0; 128], 44100, super::AudioFormat::Mono16, 0.0);
    for channel in [0, 1] {
        super::sfx::play_sample(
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
    super::sfx::play_sample(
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
    second.finish().unwrap();
}
