#![forbid(unsafe_code)]
use uqm_engine::host as source;
use uqm_rust::time::counter_abi::get_time_counter;

/// Run the earliest alarm that is due on the replay clock.
fn process_one(renderer: &uqm_engine::graphics::renderer::Renderer) -> bool {
    source::dispatch().process_one_alarm(renderer, source::now_ms())
}

#[test]
fn replay_alarms_follow_game_time_while_host_time_passes() {
    uqm_platform::install(true);
    let renderer = uqm_engine::graphics::renderer::Renderer::new();
    let (tx, rx) = std::sync::mpsc::channel();
    for deadline in [30, 10, 20] {
        source::dispatch().add_alarm_absolute_ms(
            deadline,
            {
                let tx = tx.clone();
                move |_: &uqm_engine::graphics::renderer::Renderer, ()| tx.send(deadline).unwrap()
            },
            (),
        );
    }
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert_eq!(get_time_counter(), 0);
    assert!(!process_one(&renderer));
    source::advance_to(17); // 20 ms, truncated from 840-Hz game ticks.
    assert!(process_one(&renderer));
    assert_eq!(rx.try_recv(), Ok(10));
    assert!(process_one(&renderer));
    assert_eq!(rx.try_recv(), Ok(20));
    assert!(!process_one(&renderer));
    let before = get_time_counter();
    source::process_async(&renderer);
    assert_eq!(get_time_counter(), before);
    std::thread::sleep(std::time::Duration::from_millis(10));
    assert!(!process_one(&renderer));
    source::advance_to(26);
    assert!(process_one(&renderer));
    assert_eq!(rx.try_recv(), Ok(30));
    assert!(!process_one(&renderer));
    let before = get_time_counter();
    let steps = source::steps();
    // DoInput yields here even when its callback (communication responses)
    // has no frame-pacing sleep of its own.
    for _ in 0..10_001 {
        uqm_engine::threading::pacing::yield_input_loop(|| panic!("native sleep during replay"));
        assert!(get_time_counter() > before);
    }
    assert_eq!(get_time_counter(), before + 10_001);
    assert_eq!(source::steps(), steps + 10_001);
    source::dispatch().clear();
    paced_wakes_complete_streamed_audio_at_the_exact_pcm_boundary(&renderer);
}

#[cfg(test)]
fn paced_wakes_complete_streamed_audio_at_the_exact_pcm_boundary(
    renderer: &uqm_engine::graphics::renderer::Renderer,
) {
    use uqm_engine::sound::{audio_init, music, types::MusicRef};
    use uqm_engine::threading::pacing::linked::sleep_thread_until;

    let mut audio = audio_init::init_audio(source::platform()).unwrap();
    let reference = MusicRef::silent(1.0);
    music::plr_play_song(&reference, false, 0).unwrap();
    let input = uqm_engine::input::InputSession::default();
    let start = input.now().0;
    let (tx, rx) = std::sync::mpsc::channel();
    source::dispatch().add_alarm_absolute_ms(
        source::now_ms() + 1000,
        move |_: &uqm_engine::graphics::renderer::Renderer, ()| tx.send(()).unwrap(),
        (),
    );
    sleep_thread_until(renderer, &input, start + 839);
    assert_eq!(input.now().0, start + 839);
    assert!(music::plr_playing(&reference));
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert!(music::plr_playing(&reference));
    sleep_thread_until(renderer, &input, start + 840);
    let playing_at_end = music::plr_playing(&reference);
    assert!(
        rx.try_recv().is_err(),
        "wake advancement does not dispatch a second callback round"
    );
    sleep_thread_until(renderer, &input, start + 840);
    assert_eq!(rx.try_recv(), Ok(()));
    music::plr_stop(&reference).unwrap();
    audio.finish().unwrap();
    assert!(
        !playing_at_end,
        "streamed audio must finish at the paced replay wake"
    );
}
