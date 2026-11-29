//! Frame-pacing sleeps: `SleepThread` and `SleepThreadUntil`.
//!
//! With `RUST_OWNS_MAIN` the game runs on a single thread, so every sleep
//! doubles as the point where SDL events are pumped and the draw command
//! queue is flushed. Flushing renders, reads back, presents and (under the
//! automation harness) waits for an acknowledgement, which can take tens of
//! milliseconds. `sleep_until` therefore flushes first and only then reads
//! the clock, so the time spent flushing counts against the frame period
//! instead of being added to it.
//!
//! Every sleep inside `sleep_until` is timed against the monotonic clock.
//! Each window of [`WINDOW_SLEEPS`] sleeps is summarised on stderr as one
//! `pacing:` line, so late wake-ups show up in any log of a run.

/// Converts game time units to milliseconds, saturating at `u32::MAX`.
fn ticks_to_ms(ticks: u32) -> u32 {
    crate::time::units::GameTicks(ticks).milliseconds()
}

/// Sleeps summarised by each `pacing:` report line.
pub const WINDOW_SLEEPS: usize = 240;

/// Timing of one window of sleeps, kept in fixed-size storage so recording
/// never allocates. All durations are microseconds.
pub struct PacingStats {
    sleeps: usize,
    requested_us: u64,
    actual_us: u64,
    flush_us: u64,
    overshoots_us: [u32; WINDOW_SLEEPS],
}

impl PacingStats {
    pub const fn new() -> Self {
        PacingStats {
            sleeps: 0,
            requested_us: 0,
            actual_us: 0,
            flush_us: 0,
            overshoots_us: [0; WINDOW_SLEEPS],
        }
    }

    /// Adds time spent pumping events and flushing graphics.
    pub fn record_flush(&mut self, elapsed_us: u64) {
        self.flush_us += elapsed_us;
    }

    /// Records one sleep. Returns the report line once the window is full
    /// and starts a new window.
    pub fn record_sleep(&mut self, requested_us: u64, actual_us: u64) -> Option<String> {
        let overshoot_us = actual_us.saturating_sub(requested_us);
        self.overshoots_us[self.sleeps] = u32::try_from(overshoot_us).unwrap_or(u32::MAX);
        self.sleeps += 1;
        self.requested_us += requested_us;
        self.actual_us += actual_us;
        if self.sleeps < WINDOW_SLEEPS {
            return None;
        }

        let mut sorted = self.overshoots_us;
        sorted.sort_unstable();
        let report = format!(
            "pacing: sleeps={} requested_ms={} actual_ms={} overshoot_p50_ms={} \
             overshoot_p90_ms={} overshoot_max_ms={} flush_ms={}",
            WINDOW_SLEEPS,
            format_ms(self.requested_us),
            format_ms(self.actual_us),
            format_ms(u64::from(nearest_rank(&sorted, 50))),
            format_ms(u64::from(nearest_rank(&sorted, 90))),
            format_ms(u64::from(sorted[WINDOW_SLEEPS - 1])),
            format_ms(self.flush_us),
        );
        *self = PacingStats::new();
        Some(report)
    }
}

impl Default for PacingStats {
    fn default() -> Self {
        PacingStats::new()
    }
}

/// Nearest-rank percentile of an ascending, full window.
fn nearest_rank(sorted: &[u32; WINDOW_SLEEPS], percent: usize) -> u32 {
    sorted[(WINDOW_SLEEPS * percent).div_ceil(100) - 1]
}

/// Microseconds as milliseconds with one decimal, truncated.
fn format_ms(us: u64) -> String {
    format!("{}.{}", us / 1000, us % 1000 / 100)
}

/// The outside world a sleep depends on: game clock, async work, graphics
/// flushing and the actual sleeping.
pub trait PacingEnv {
    /// Run pending callbacks and due alarms.
    fn process_async(&mut self);
    /// Pump window events and flush the draw command queue.
    fn pump_and_flush(&mut self);
    /// Current game time in `ONE_SECOND` units.
    fn now_ticks(&self) -> u32;
    /// Milliseconds until the next async work is due; `u32::MAX` for none.
    fn async_wait_ms(&self) -> u32;
    /// Block the calling thread.
    fn sleep_ms(&mut self, ms: u32);
    /// Monotonic clock in microseconds, independent of the game clock.
    fn monotonic_us(&self) -> u64;
    fn record_flush(&mut self, elapsed_us: u64);
    fn record_sleep(&mut self, requested_us: u64, actual_us: u64) -> Option<String>;
    /// Emit one `pacing:` report line.
    fn report(&mut self, line: &str);
}

/// Wait at DoInput's native yield boundary without flushing partial draws.
pub fn yield_input_loop(native_yield: impl FnOnce()) {
    if crate::host::is_replay() {
        // The native 1 ms sleep rounds up to one 840-Hz replay tick.
        crate::host::advance_to(crate::host::now_ticks().saturating_add(1));
    } else {
        native_yield();
    }
}

/// Sleep until the game clock reaches `wake_time`, servicing async work and
/// the display on every pass. The display is serviced even when `wake_time`
/// has already passed, since nothing else drains the draw command queue.
pub fn sleep_until(env: &mut impl PacingEnv, wake_time: u32) {
    loop {
        env.process_async();
        let flush_start_us = env.monotonic_us();
        env.pump_and_flush();
        let flush_us = env.monotonic_us().saturating_sub(flush_start_us);
        env.record_flush(flush_us);

        let now = env.now_ticks();
        let Some(remaining) = crate::time::units::GameTickDeadline(wake_time)
            .remaining(crate::time::units::GameTickDeadline(now))
        else {
            return;
        };

        let remaining_ms = remaining.milliseconds();
        let sleep_ms = remaining_ms.min(env.async_wait_ms());
        let sleep_start_us = env.monotonic_us();
        env.sleep_ms(sleep_ms);
        let actual_us = env.monotonic_us().saturating_sub(sleep_start_us);
        if let Some(line) = env.record_sleep(u64::from(sleep_ms) * 1000, actual_us) {
            env.report(&line);
        }
    }
}

/// Service the display, then block for `duration` game time units.
pub fn sleep_for(env: &mut impl PacingEnv, duration: u32) {
    env.pump_and_flush();
    env.sleep_ms(ticks_to_ms(duration));
}

/// Game-thread pacing admitted by a retained graphics context.
pub struct GameThreadPacer {
    _context: crate::graphics::context::ContextLease,
    input: crate::input::InputSession,
}
impl GameThreadPacer {
    pub fn new(
        context: crate::graphics::context::ContextLease,
        input: crate::input::InputSession,
    ) -> Self {
        Self {
            _context: context,
            input,
        }
    }
    pub fn now(&self) -> u32 {
        self.input.now().0
    }
    pub fn sleep_for(&mut self, duration: u32) {
        let renderer = self._context.renderer();
        renderer.require_initialized("pacing");
        linked::sleep_thread(renderer, &self.input, duration);
    }

    pub fn sleep_until(&mut self, deadline: u32) {
        let renderer = self._context.renderer();
        renderer.require_initialized("pacing");
        linked::sleep_thread_until(renderer, &self.input, deadline);
    }
}

pub mod linked {
    use super::{sleep_for, sleep_until, PacingEnv};
    use std::time::Duration;

    use crate::graphics::renderer::Renderer;
    use crate::time::counter_abi::get_time_counter;

    struct GameThread<'a> {
        renderer: &'a Renderer,
        input: &'a crate::input::InputSession,
    }

    impl PacingEnv for GameThread<'_> {
        fn process_async(&mut self) {
            crate::host::process_async(self.renderer);
        }

        fn pump_and_flush(&mut self) {
            crate::graphics::events::process_events(self.renderer, self.input);
            self.renderer.flush();
        }

        fn now_ticks(&self) -> u32 {
            get_time_counter()
        }

        fn async_wait_ms(&self) -> u32 {
            crate::host::async_wait_ms()
        }

        fn sleep_ms(&mut self, ms: u32) {
            crate::host::sleep_precise(Duration::from_millis(u64::from(ms)));
        }

        fn monotonic_us(&self) -> u64 {
            u64::try_from(crate::host::elapsed().as_micros()).unwrap_or(u64::MAX)
        }

        fn record_flush(&mut self, elapsed_us: u64) {
            self.input
                .pacing_stats
                .borrow_mut()
                .record_flush(elapsed_us);
        }

        fn record_sleep(&mut self, requested_us: u64, actual_us: u64) -> Option<String> {
            self.input
                .pacing_stats
                .borrow_mut()
                .record_sleep(requested_us, actual_us)
        }

        fn report(&mut self, line: &str) {
            eprintln!("{line}");
        }
    }

    fn replay_sleep(renderer: &Renderer, wake: u32) {
        crate::host::process_async(renderer);
        renderer.flush();
        crate::host::advance_to(wake);
        crate::sound::stream::advance_replay();
    }

    pub(crate) fn replay_sleep_for(renderer: &Renderer, duration: u32) {
        replay_sleep(renderer, get_time_counter().saturating_add(duration));
    }

    /// Sleep for `sleep_time` game time units after servicing the display
    /// of `renderer`.
    pub fn sleep_thread(renderer: &Renderer, input: &crate::input::InputSession, sleep_time: u32) {
        input.assert_live();
        if crate::host::is_replay() {
            replay_sleep_for(renderer, sleep_time);
        } else {
            sleep_for(&mut GameThread { renderer, input }, sleep_time);
        }
    }

    /// Sleep until the game clock reaches `wake_time`.
    pub fn sleep_thread_until(
        renderer: &Renderer,
        input: &crate::input::InputSession,
        wake_time: u32,
    ) {
        input.assert_live();
        if crate::host::is_replay() {
            replay_sleep(renderer, wake_time);
        } else {
            sleep_until(&mut GameThread { renderer, input }, wake_time);
        }
    }
}

#[cfg(test)]
#[path = "pacing_tests.rs"]
mod tests;
