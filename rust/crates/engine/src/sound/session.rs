//! The installed audio endpoint borrows a session; it never keeps workers alive.
use parking_lot::{Mutex, RwLock};
use std::sync::{atomic::AtomicBool, Arc, Weak};

use super::mixer::{mix::MixerState, source::MixerSource};
use super::types::{SoundSource, NUM_SOUNDSOURCES};

type Entry<T> = Option<Arc<Mutex<T>>>;
type Pool<T> = Arc<Mutex<Vec<Entry<T>>>>;

pub(super) struct Playback {
    pub(super) mixer: Arc<Mutex<Option<MixerState>>>,
    pub(super) mixer_buffers: Arc<super::mixer::buffer::BufferStorage>,
    pub(super) mixer_sources: Pool<MixerSource>,
    pub(super) sources: Vec<Arc<Mutex<SoundSource>>>,
    pub(super) stream: super::stream::StreamEngine,
    pub(super) track: Arc<Mutex<super::trackplayer::TrackPlayerState>>,
    pub(super) music: Arc<Mutex<super::music::MusicState>>,
    pub(super) sfx: Arc<Mutex<super::sfx::SfxState>>,
    pub(super) volume: Arc<Mutex<super::control::VolumeState>>,
    pub(super) tags_dispatching: AtomicBool,
    pub(super) agc: Arc<Mutex<super::stream::AgcState>>,
}

impl Playback {
    pub(super) fn new() -> Self {
        Self {
            mixer: Arc::new(Mutex::new(None)),
            mixer_buffers: Arc::default(),
            mixer_sources: Arc::default(),
            sources: (0..NUM_SOUNDSOURCES)
                .map(|_| Arc::new(Mutex::new(SoundSource::new())))
                .collect(),
            stream: super::stream::StreamEngine::new(),
            track: Arc::new(Mutex::new(super::trackplayer::TrackPlayerState::new())),
            music: Arc::new(Mutex::new(super::music::MusicState::new())),
            sfx: Arc::new(Mutex::new(super::sfx::SfxState::new())),
            volume: Arc::new(Mutex::new(super::control::VolumeState::new())),
            tags_dispatching: AtomicBool::new(false),
            agc: Arc::new(Mutex::new(super::stream::AgcState::new())),
        }
    }
}

static INSTALLED: RwLock<Weak<Playback>> = RwLock::new(Weak::new());

pub(super) fn install(playback: &Arc<Playback>) {
    let mut installed = INSTALLED.write();
    assert!(
        installed.upgrade().is_none(),
        "audio session already acquired"
    );
    *installed = Arc::downgrade(playback);
}

pub(super) fn installed() -> Option<Arc<Playback>> {
    if let Some(state) = INSTALLED.read().upgrade() {
        return Some(state);
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        static FIXTURE: std::sync::LazyLock<Arc<Playback>> =
            std::sync::LazyLock::new(|| Arc::new(Playback::new()));
        Some(FIXTURE.clone())
    }
    #[cfg(not(any(test, feature = "test-support")))]
    None
}

pub(super) fn state() -> Arc<Playback> {
    installed().unwrap_or_else(|| panic!("audio operation outside its acquired session"))
}
