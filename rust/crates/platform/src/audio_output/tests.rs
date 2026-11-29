use super::*;

#[test]
fn a_panicking_mixer_leaves_silence_and_a_working_one_fills_the_buffer() {
    let mut working: FillAudio = Box::new(|output: &mut [f32]| output.fill(0.5));
    let mut output = [0.0; 4];
    assert!(fill_output(&mut working, &mut output));
    assert_eq!(output, [0.5; 4]);
    let mut broken: FillAudio = Box::new(|_: &mut [f32]| panic!("mixer"));
    assert!(!fill_output(&mut broken, &mut output));
    assert_eq!(output, [0.0; 4]);
}

#[test]
fn the_pump_starts_and_stops_with_or_without_a_device() {
    if let Some(output) = start(Box::new(|output: &mut [f32]| output.fill(0.0))) {
        output.stop().unwrap();
    }
}

#[test]
fn no_device_and_failed_open_release_the_callback_before_return_and_allow_retry() {
    for error in [
        "no output audio device found",
        "failed to build output stream",
        "failed to start playback",
    ] {
        let owner = Arc::new(());
        let retained = Arc::downgrade(&owner);
        let fill: FillAudio = Box::new(move |output| {
            let _ = &owner;
            output.fill(0.0);
        });
        let output = start_with::<()>(fill, move |_, _, _| Err(error.to_owned()));
        assert!(output.is_none());
        assert!(
            retained.upgrade().is_none(),
            "failed device cannot retain pending callback"
        );
        let output = start_with(Box::new(|_| {}), |_, _, _| Ok(())).unwrap();
        output.stop().unwrap();
    }
}

#[test]
fn worker_and_callback_panics_are_reported_after_join() {
    for worker_panics in [false, true] {
        let (shutdown, stop) = mpsc::channel();
        let output = Box::new(CpalOutput {
            shutdown,
            thread: std::thread::spawn(move || {
                let _ = stop.recv();
                assert!(!worker_panics, "worker failure");
            }),
            failed: Arc::new(AtomicBool::new(!worker_panics)),
            stats: Arc::default(),
        });
        let error = output.stop().unwrap_err();
        assert!(error.contains(if worker_panics {
            "worker panicked"
        } else {
            "callback failed"
        }));
    }
}

struct PendingCallback {
    worker: Option<std::thread::JoinHandle<()>>,
    joining: mpsc::Sender<()>,
}

impl Drop for PendingCallback {
    fn drop(&mut self) {
        let notified = self.joining.send(());
        assert!(notified.is_ok(), "join notification failed: {notified:?}");
        let Some(worker) = self.worker.take() else {
            panic!("pending callback has no worker");
        };
        assert!(worker.join().is_ok(), "pending callback worker panicked");
    }
}

#[test]
fn stop_joins_a_pending_callback_before_releasing_its_owner() {
    let owner = Arc::new(());
    let retained = Arc::downgrade(&owner);
    let (entered, entry) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let (joining, join_started) = mpsc::channel();
    let fill: FillAudio = Box::new(move |_| {
        let _ = &owner;
        entered.send(()).unwrap();
        released.recv().unwrap();
    });
    let output = start_with(fill, move |mut fill, _, _| {
        Ok(PendingCallback {
            worker: Some(std::thread::spawn(move || fill(&mut [0.0; 2]))),
            joining,
        })
    })
    .unwrap();
    entry.recv_timeout(Duration::from_secs(2)).unwrap();
    let (done, completed) = mpsc::channel();
    let stopping = std::thread::spawn(move || {
        done.send(output.stop()).unwrap();
    });
    join_started.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(
        completed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    assert!(retained.upgrade().is_some());
    release.send(()).unwrap();
    completed
        .recv_timeout(Duration::from_secs(2))
        .unwrap()
        .unwrap();
    stopping.join().unwrap();
    assert!(retained.upgrade().is_none());
}

#[test]
fn callback_overruns_are_measured_against_the_requested_pcm_duration() {
    let stats = CallbackStats::default();
    stats.record(882, Duration::from_millis(9));
    stats.record(882, Duration::from_millis(10));
    stats.record(882, Duration::from_millis(11));
    assert_eq!(stats.calls.load(Ordering::Relaxed), 3);
    assert_eq!(stats.overruns.load(Ordering::Relaxed), 1);
    assert_eq!(stats.longest_ns.load(Ordering::Relaxed), 11_000_000);
}
