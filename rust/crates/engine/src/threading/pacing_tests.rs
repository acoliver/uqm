use super::*;

#[test]
fn linked_sleep_entry_points_use_rust_signatures_and_unsigned_ticks() {
    let _: fn(&crate::graphics::renderer::Renderer, &crate::input::InputSession, u32) =
        super::linked::sleep_thread;
    let _: fn(&crate::graphics::renderer::Renderer, &crate::input::InputSession, u32) =
        super::linked::sleep_thread_until;
}

/// Scripted clock. Flushes cost the scripted number of ticks (zero once
/// the script runs out), sleeping advances the clock by the milliseconds
/// requested, and a pending async wait is cleared once a sleep happened.
struct FakeEnv {
    now: u32,
    flush_costs: Vec<u32>,
    async_wait_ms: u32,
    async_processed: u32,
    flushes: u32,
    sleeps: Vec<u32>,
    /// Monotonic clock; advances with every flush and sleep.
    mono_us: u64,
    /// Extra microseconds each successive sleep oversleeps by.
    late_us: Vec<u64>,
    stats: PacingStats,
    reports: Vec<String>,
}

impl FakeEnv {
    fn at(now: u32) -> Self {
        FakeEnv {
            now,
            flush_costs: Vec::new(),
            async_wait_ms: u32::MAX,
            async_processed: 0,
            flushes: 0,
            sleeps: Vec::new(),
            mono_us: 0,
            late_us: Vec::new(),
            stats: PacingStats::new(),
            reports: Vec::new(),
        }
    }
}

impl PacingEnv for FakeEnv {
    fn process_async(&mut self) {
        self.async_processed += 1;
        // A due alarm fires during processing; none are left afterwards.
        if self.async_wait_ms != u32::MAX && !self.sleeps.is_empty() {
            self.async_wait_ms = u32::MAX;
        }
    }

    fn pump_and_flush(&mut self) {
        self.flushes += 1;
        if !self.flush_costs.is_empty() {
            let cost = self.flush_costs.remove(0);
            self.now = self.now.wrapping_add(cost);
            self.mono_us += u64::from(cost) * 1000;
        }
    }

    fn now_ticks(&self) -> u32 {
        self.now
    }

    fn async_wait_ms(&self) -> u32 {
        self.async_wait_ms
    }

    fn sleep_ms(&mut self, ms: u32) {
        self.sleeps.push(ms);
        // Round up so the fake clock never wakes early.
        self.now = self.now.wrapping_add((ms * 840).div_ceil(1000));
        let late_us = if self.late_us.is_empty() {
            0
        } else {
            self.late_us.remove(0)
        };
        self.mono_us += u64::from(ms) * 1000 + late_us;
    }

    fn monotonic_us(&self) -> u64 {
        self.mono_us
    }

    fn record_flush(&mut self, elapsed_us: u64) {
        self.stats.record_flush(elapsed_us);
    }

    fn record_sleep(&mut self, requested_us: u64, actual_us: u64) -> Option<String> {
        self.stats.record_sleep(requested_us, actual_us)
    }

    fn report(&mut self, line: &str) {
        self.reports.push(line.to_string());
    }
}

#[test]
fn ticks_convert_to_whole_milliseconds() {
    assert_eq!(ticks_to_ms(0), 0);
    assert_eq!(ticks_to_ms(1), 1);
    assert_eq!(ticks_to_ms(35), 41);
    assert_eq!(ticks_to_ms(840), 1000);
    assert_eq!(ticks_to_ms(u32::MAX), u32::MAX);
}

#[test]
fn sleep_is_measured_from_the_clock_after_the_flush() {
    let mut env = FakeEnv::at(1000);
    env.flush_costs = vec![17];

    // One 35-tick (41 ms) frame period, of which the flush used 17 ticks.
    sleep_until(&mut env, 1035);

    assert_eq!(env.sleeps[0], 21, "18 ticks remain after the flush");
    assert!(env.now >= 1035);
}

#[test]
fn a_wake_time_already_passed_still_flushes_once_and_returns() {
    let mut env = FakeEnv::at(1000);

    sleep_until(&mut env, 500);

    assert_eq!(env.flushes, 1);
    assert_eq!(env.async_processed, 1);
    assert!(env.sleeps.is_empty());
}

#[test]
fn a_flush_that_overruns_the_frame_returns_without_sleeping() {
    let mut env = FakeEnv::at(1000);
    env.flush_costs = vec![40];

    sleep_until(&mut env, 1035);

    assert_eq!(env.flushes, 1);
    assert!(env.sleeps.is_empty());
}

#[test]
fn a_pending_alarm_shortens_the_sleep() {
    let mut env = FakeEnv::at(1000);
    env.async_wait_ms = 5;

    sleep_until(&mut env, 1035);

    // 5 ms for the alarm (5 ticks of clock), leaving 30 ticks (35 ms).
    assert_eq!(env.sleeps, vec![5, 35]);
    assert_eq!(env.async_processed, 3);
}

#[test]
fn an_alarm_later_than_the_wake_time_does_not_extend_the_sleep() {
    let mut env = FakeEnv::at(1000);
    env.async_wait_ms = 500;

    sleep_until(&mut env, 1035);

    assert_eq!(env.sleeps, vec![41]);
}

#[test]
fn an_overdue_alarm_wakes_the_loop_without_sleeping() {
    let mut env = FakeEnv::at(1000);
    env.async_wait_ms = 0;

    sleep_until(&mut env, 1035);

    assert_eq!(env.sleeps, vec![0, 41]);
}

#[test]
fn sleep_for_flushes_then_sleeps_the_whole_duration() {
    let mut env = FakeEnv::at(1000);
    env.flush_costs = vec![17];

    sleep_for(&mut env, 420);

    assert_eq!(env.flushes, 1);
    assert_eq!(env.sleeps, vec![500]);
}

#[test]
fn a_full_window_reports_literal_percentiles() {
    let mut stats = PacingStats::new();
    let mut report = None;
    // Sleep n (1..=240) requests 10 ms and wakes n ms late.
    for late_ms in 1..=WINDOW_SLEEPS as u64 {
        assert!(report.is_none(), "reported before the window was full");
        report = stats.record_sleep(10_000, 10_000 + late_ms * 1000);
    }

    assert_eq!(
        report.as_deref(),
        Some(
            "pacing: sleeps=240 requested_ms=2400.0 actual_ms=31320.0 \
             overshoot_p50_ms=120.0 overshoot_p90_ms=216.0 \
             overshoot_max_ms=240.0 flush_ms=0.0"
        )
    );
}

#[test]
fn early_wakeups_count_as_zero_overshoot_and_the_window_restarts() {
    let mut stats = PacingStats::new();
    stats.record_flush(1_500);
    stats.record_flush(2_250);
    let mut first = None;
    for _ in 0..WINDOW_SLEEPS {
        first = stats.record_sleep(5_000, 4_000);
    }

    assert_eq!(
        first.as_deref(),
        Some(
            "pacing: sleeps=240 requested_ms=1200.0 actual_ms=960.0 \
             overshoot_p50_ms=0.0 overshoot_p90_ms=0.0 \
             overshoot_max_ms=0.0 flush_ms=3.7"
        )
    );
    assert!(stats.record_sleep(1_000, 1_000).is_none(), "new window");
}

#[test]
fn sleep_until_measures_each_sleep_and_the_flush() {
    let mut env = FakeEnv::at(1000);
    env.flush_costs = vec![2];
    env.late_us = vec![7_000];

    sleep_until(&mut env, 1035);

    // The 2-tick flush leaves 33 ticks (39 ms), which woke 7 ms late.
    assert_eq!(env.sleeps, vec![39]);
    assert_eq!(env.stats.sleeps, 1);
    assert_eq!(env.stats.requested_us, 39_000);
    assert_eq!(env.stats.actual_us, 46_000);
    assert_eq!(env.stats.flush_us, 2_000);
    assert_eq!(env.stats.overshoots_us[0], 7_000);
    assert!(env.reports.is_empty());
}

#[test]
fn sleep_until_emits_one_report_per_full_window() {
    let mut env = FakeEnv::at(1000);
    let mut wake = 1000;
    for _ in 0..WINDOW_SLEEPS {
        wake += 35;
        env.late_us.push(3_000);
        sleep_until(&mut env, wake);
    }

    assert_eq!(env.reports.len(), 1);
    assert!(env.reports[0].starts_with("pacing: sleeps=240 "));
    assert!(env.reports[0].contains(" overshoot_p50_ms=3.0 "));
    assert_eq!(env.stats.sleeps, 0, "window restarted after the report");
}

#[test]
fn a_tick_deadline_across_wrap_waits_and_flushes_at_wake() {
    let mut env = FakeEnv::at(u32::MAX - 10);
    sleep_until(&mut env, 10);
    assert_eq!(env.sleeps, [25]);
    assert_eq!(env.now, 10);
    assert_eq!(env.flushes, 2);
}

#[test]
#[serial_test::serial]
fn a_due_alarm_can_reenter_the_linked_pacer() {
    const CHILD: &str = "UQM_PACING_REENTRANT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "threading::pacing::tests::a_due_alarm_can_reenter_the_linked_pacer",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "reentrant pacer child failed: {output:?}"
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
            "child must run the reentrant test: {output:?}"
        );
        return;
    }
    let (done, watchdog) = std::sync::mpsc::channel();
    let watcher = std::thread::spawn(move || {
        if watchdog
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_err()
        {
            eprintln!("reentrant paced wait failed to return");
            std::process::abort();
        }
    });
    thread_local! { static INPUT: crate::input::InputSession = crate::input::InputSession::default(); }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::host::dispatch().add_alarm_absolute_ms(
        crate::host::now_ms(),
        move |renderer: &crate::graphics::renderer::Renderer, ()| {
            INPUT.with(|input| super::linked::sleep_thread_until(renderer, input, 0));
            tx.send("nested returned").unwrap();
        },
        (),
    );
    let renderer = crate::graphics::renderer::Renderer::new();
    INPUT.with(|input| super::linked::sleep_thread_until(&renderer, input, 0));
    assert_eq!(rx.try_recv().unwrap(), "nested returned");
    done.send(()).unwrap();
    watcher.join().unwrap();
}
