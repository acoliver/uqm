//! The default output device pulls 44.1 kHz stereo from device-owned cursors.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use uqm_engine::host::{AudioOutput, FillAudio};

#[derive(Default)]
struct CallbackStats {
    calls: AtomicU64,
    overruns: AtomicU64,
    longest_ns: AtomicU64,
}

impl CallbackStats {
    fn record(&self, samples: usize, elapsed: Duration) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let nanos = elapsed.as_nanos().min(u128::from(u64::MAX)) as u64;
        self.longest_ns.fetch_max(nanos, Ordering::Relaxed);
        if elapsed.as_secs_f64() > samples as f64 / 88200.0 {
            self.overruns.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The cpal stream stays on its acquiring thread because it is not Send.
struct CpalOutput {
    shutdown: mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
    failed: Arc<AtomicBool>,
    stats: Arc<CallbackStats>,
}

impl AudioOutput for CpalOutput {
    fn stop(self: Box<Self>) -> Result<(), String> {
        let _ = self.shutdown.send(());
        self.thread
            .join()
            .map_err(|_| "mixer output worker panicked".to_owned())?;
        eprintln!(
            "[mixer_pump] callbacks={} overruns={} longest_ns={}",
            self.stats.calls.load(Ordering::Relaxed),
            self.stats.overruns.load(Ordering::Relaxed),
            self.stats.longest_ns.load(Ordering::Relaxed)
        );
        if self.failed.load(Ordering::Acquire) {
            return Err("mixer output callback failed".into());
        }
        Ok(())
    }
}

/// Failed acquisition returns no output owner. It cannot leave an idle worker
/// pretending to own a working device.
pub fn start(fill: FillAudio) -> Option<Box<dyn AudioOutput>> {
    start_with(fill, open)
}

fn start_with<R: 'static>(
    fill: FillAudio,
    open: impl FnOnce(FillAudio, Arc<AtomicBool>, Arc<CallbackStats>) -> Result<R, String>
        + Send
        + 'static,
) -> Option<Box<dyn AudioOutput>> {
    let (shutdown, stop) = mpsc::channel();
    let (admitted, admission) = mpsc::channel();
    let failed = Arc::new(AtomicBool::new(false));
    let callback_failed = failed.clone();
    let stats = Arc::new(CallbackStats::default());
    let callback_stats = stats.clone();
    let thread = std::thread::Builder::new()
        .name("mixer pump".into())
        .spawn(move || {
            let stream = match open(fill, callback_failed, callback_stats) {
                Ok(stream) => stream,
                Err(error) => {
                    eprintln!("[mixer_pump] {error}");
                    return;
                }
            };
            if admitted.send(()).is_ok() {
                let _ = stop.recv();
            }
            drop(stream);
        })
        .ok()?;
    if admission.recv().is_err() {
        if thread.join().is_err() {
            eprintln!("[mixer_pump] device acquisition worker panicked");
        }
        return None;
    }
    Some(Box::new(CpalOutput {
        shutdown,
        thread,
        failed,
        stats,
    }))
}

const MIXER_FORMAT: cpal::StreamConfig = cpal::StreamConfig {
    channels: 2,
    sample_rate: cpal::SampleRate(44100),
    buffer_size: cpal::BufferSize::Default,
};

fn open(
    mut fill: FillAudio,
    failed: Arc<AtomicBool>,
    stats: Arc<CallbackStats>,
) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output audio device found")?;
    let device_failed = failed.clone();
    let stream = device
        .build_output_stream(
            &MIXER_FORMAT,
            move |output: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let start = Instant::now();
                if failed.load(Ordering::Acquire) {
                    output.fill(0.0);
                } else if !fill_output(&mut fill, output) {
                    failed.store(true, Ordering::Release);
                }
                stats.record(output.len(), start.elapsed());
            },
            move |error| {
                eprintln!("[mixer_pump] audio stream error: {error}");
                device_failed.store(true, Ordering::Release);
            },
            None,
        )
        .map_err(|error| format!("failed to build output stream: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("failed to start playback: {error}"))?;
    Ok(stream)
}

fn fill_output(fill: &mut FillAudio, output: &mut [f32]) -> bool {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    if catch_unwind(AssertUnwindSafe(|| fill(output))).is_err() {
        output.fill(0.0);
        return false;
    }
    true
}

#[cfg(test)]
mod tests;
