//! A running movie owns both its picture cursor and its voices.
use super::player::VideoPlayer;
use crate::sound::{audio_device, resource_types::LoadedMusic};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

thread_local! {
    // Reconfiguration can cancel the live movie without owning its resources.
    static ACTIVE: RefCell<Weak<RefCell<Movie>>> = RefCell::default();
}

pub(super) struct Movie {
    pub player: Option<VideoPlayer>,
    pub embedded_audio: u32,
    pub audio: Option<LoadedMusic>,
    pub speech: Option<LoadedMusic>,
}

impl Movie {
    pub fn install(self) -> Rc<RefCell<Self>> {
        stop_active();
        let movie = Rc::new(RefCell::new(self));
        ACTIVE.with(|active| *active.borrow_mut() = Rc::downgrade(&movie));
        movie
    }

    pub fn stop(&mut self) {
        self.player = None;
        let audio = std::mem::take(&mut self.embedded_audio);
        if audio != 0 {
            audio_device::stop(audio);
        }
        if self.speech.take().is_some() {
            crate::sound::heart_ffi::snd_stop_speech();
        }
        self.audio = None;
    }

    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(VideoPlayer::playing)
    }

    pub fn position(&self) -> u32 {
        if self.playing() {
            self.player.as_ref().map_or(0, VideoPlayer::position_ms)
        } else {
            0
        }
    }
}

pub(super) fn stop_active() {
    let movie = ACTIVE.with(|active| std::mem::take(&mut *active.borrow_mut()).upgrade());
    if let Some(movie) = movie {
        movie.borrow_mut().stop();
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
pub(super) fn active() -> Option<Rc<RefCell<Movie>>> {
    ACTIVE.with(|active| active.borrow().upgrade())
}
