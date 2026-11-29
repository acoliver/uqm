//! Game-thread registration and cooperative task switching.
//! The retained input driver owns event pumping.
use super::task_switch;
use crate::host::thread_number;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The game thread, which owns SDL dispatch and the draw queue.
static GAME_THREAD: Mutex<Option<u64>> = Mutex::new(None);
/// Between `init_game_thread` and `uninit_game_thread`.
static INITIALIZED: AtomicBool = AtomicBool::new(false);

fn on_game_thread() -> bool {
    *GAME_THREAD
        .lock()
        .unwrap_or_else(|error| panic!("thread owner lock: {error}"))
        == Some(thread_number())
}

/// Declare the calling thread the game thread (C: `InitThreadSystem`).
pub fn init_game_thread() {
    assert!(
        !INITIALIZED.swap(true, Ordering::SeqCst),
        "thread system already initialized"
    );
    *GAME_THREAD
        .lock()
        .unwrap_or_else(|error| panic!("thread owner lock: {error}")) = Some(thread_number());
}

/// Retire the thread system once every worker has stopped
/// (C: `UnInitThreadSystem`).
pub fn uninit_game_thread() {
    assert!(
        on_game_thread(),
        "thread retirement requires the owner thread"
    );
    INITIALIZED.store(false, Ordering::SeqCst);
    *GAME_THREAD
        .lock()
        .unwrap_or_else(|error| panic!("thread owner lock: {error}")) = None;
}

/// Yield without dispatching input; the frame driver pumps its retained session.
pub fn yield_task() {
    task_switch();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn only_the_registered_owner_can_retire_the_game_thread() {
        init_game_thread();
        assert!(std::thread::spawn(uninit_game_thread).join().is_err());
        assert!(on_game_thread());
        uninit_game_thread();
        assert!(!on_game_thread());
    }
}
