use super::FadeState;
use parking_lot::{Condvar, Mutex};
use std::sync::{atomic::AtomicBool, Arc};

/// Decoder work and output owned by one audio session.
pub(crate) struct StreamEngine {
    /// Fade state — protected by its own mutex, separate from sources.
    pub(super) fade: Arc<Mutex<FadeState>>,
    /// Decoder thread handle.
    pub(super) decoder_thread: Arc<Mutex<Option<Box<dyn crate::host::Worker>>>>,
    pub(super) source_handles: Arc<Mutex<Vec<usize>>>,
    /// Shutdown flag for decoder thread.
    pub(super) shutdown: AtomicBool,
    /// Condvar to wake the decoder thread when a stream starts.
    pub(super) wake: Condvar,
    /// Mutex paired with the condvar.
    pub(super) wake_mutex: Mutex<()>,
    pub(super) replay_mixer: Arc<Mutex<Option<crate::sound::replay_audio::ReplayMixer>>>,
    pub(super) output: Arc<Mutex<Option<Box<dyn crate::host::AudioOutput>>>>,
}

impl StreamEngine {
    #[cfg(any(feature = "audio_heart", test, feature = "test-support"))]
    pub(crate) fn new() -> Self {
        StreamEngine {
            fade: Arc::new(Mutex::new(FadeState::new())),
            decoder_thread: Arc::new(Mutex::new(None)),
            source_handles: Arc::new(Mutex::new(Vec::new())),
            shutdown: AtomicBool::new(false),
            wake: Condvar::new(),
            wake_mutex: Mutex::new(()),
            replay_mixer: Arc::new(Mutex::new(None)),
            output: Arc::new(Mutex::new(None)),
        }
    }
}
