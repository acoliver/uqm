//! Movie resources and identified, synchronous playback.

use super::descriptor::Descriptor;
use super::movie::Movie;
use super::player::VideoPlayer;
use crate::io::Dir;
use crate::logging::diagnostic;
use crate::resource::{AssetContext, AssetLoadError, FileError};
use crate::sound::audio_device::{self, PcmClip};
use crate::sound::decoder::{DecodeError, Decoder};
use crate::sound::dukaud::DukAudDecoder;
use crate::sound::resource_types::LoadedMusic;
use std::cell::RefCell;
use std::ffi::CStr;
use std::rc::Rc;

const NO_LOOP: u32 = u32::MAX;

/// Cancel the entire live movie, including its embedded voice, on mode change or quit.
pub fn stop_player() {
    super::movie::stop_active();
}

struct Clip {
    player: VideoPlayer,
    soundtrack: Option<PcmClip>,
    width: u32,
    height: u32,
}

impl Clip {
    fn open(files: &Dir, path: &CStr, looping: bool) -> Result<Self, FileError> {
        let filename = path
            .to_str()
            .map_err(|error| FileError::at(path.to_string_lossy().as_ref(), error))?;
        if !filename.ends_with(".duk") {
            return Err(FileError::invalid(filename, "unsupported video extension"));
        }
        let components = super::files::Components::read(files, filename)?;
        let decoder = components.picture(filename)?;
        let (width, height) = (decoder.width(), decoder.height());
        let mut audio = DukAudDecoder::new();
        let soundtrack = match audio.open_shared_data(components.duk, &components.frm) {
            Ok(()) => {
                Some(decode_soundtrack(audio, looping).map_err(|e| FileError::at(filename, e))?)
            }
            Err(error) => {
                diagnostic(&format!("RUST_VIDEO: no embedded soundtrack: {error}"));
                None
            }
        };
        let mut player = VideoPlayer::new(decoder);
        player.set_loop(looping);
        Ok(Self {
            player,
            soundtrack,
            width,
            height,
        })
    }
}

fn decode_soundtrack(mut decoder: DukAudDecoder, looping: bool) -> Result<PcmClip, DecodeError> {
    let mut pcm = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        match decoder.decode(&mut chunk) {
            Ok(0) | Err(DecodeError::EndOfFile) => break,
            Ok(count) => pcm.extend_from_slice(&chunk[..count]),
            Err(error) => return Err(error),
        }
    }
    Ok(PcmClip::from_bytes(&pcm, 22050, 2, 16, looping)
        .unwrap_or_else(|| panic!("DukAud output has a fixed PCM format")))
}

pub struct LoadedVideo(Descriptor, Dir, AssetContext);

impl LoadedVideo {
    pub fn load(
        content: &crate::resource::Content,
        resource: &CStr,
    ) -> Result<Self, AssetLoadError> {
        let resolved = content.require(resource, crate::resource::AssetKind::Video)?;
        Ok(Self(
            Descriptor::parse(resolved.descriptor.as_bytes()),
            resolved.files.clone(),
            resolved.context(resource),
        ))
    }

    pub fn play(&self) -> Result<VideoPlayback, AssetLoadError> {
        let mut clip = Clip::open(&self.1, &self.0.video, self.0.loop_frame != NO_LOOP)
            .map_err(|error| self.2.error(error))?;
        let load_optional = |path: &CStr| match LoadedMusic::load_file(&self.1, path) {
            Ok(music) => Some(music),
            Err(error) => {
                log::warn!("Optional movie track: {error}");
                None
            }
        };
        let audio = self.0.audio.as_deref().and_then(load_optional);
        let speech = self.0.speech.as_deref().and_then(load_optional);
        stop_player();
        // Preserve unsigned subtraction before centering shipped movie sizes.
        let (width, height) = crate::graphics::state::screen_dimensions();
        let x = (width as u32).wrapping_sub(clip.width) / 2;
        let y = (height as u32).wrapping_sub(clip.height) / 2;
        clip.player.set_position(x as i32, y as i32);
        clip.player.play();
        audio_device::start();
        let embedded_audio = clip.soundtrack.map_or(0, audio_device::play);
        let movie = Movie {
            player: Some(clip.player),
            embedded_audio,
            audio,
            speech,
        }
        .install();
        Ok(VideoPlayback { movie })
    }
}

/// This token owns its movie. A superseded token cannot address its replacement.
pub struct VideoPlayback {
    movie: Rc<RefCell<Movie>>,
}

impl VideoPlayback {
    pub fn is_playing(&self) -> bool {
        self.movie.borrow().playing()
    }

    pub fn position(&self) -> u32 {
        self.movie.borrow().position()
    }

    /// DUK movies retain the existing no-seek contract.
    pub fn seek(&self, _position: u32) {}

    pub fn process_frame(&self, renderer: &crate::graphics::renderer::Renderer) -> bool {
        use crate::graphics::{dcq::Screen, present};
        if !renderer.initialized() {
            return false;
        }
        // Frame publication may enter another game loop. Do not hold the movie borrow there.
        let playing = {
            let mut movie = self.movie.borrow_mut();
            let Some(player) = movie.player.as_mut() else {
                return false;
            };
            let playing = player.process_frame(&mut |frame, x, y| {
                renderer.draw_on_screen(Screen::Main, |canvas| {
                    super::player::blit_frame(canvas, frame, x, y)
                })
            });
            if !playing {
                movie.stop();
            }
            playing
        };
        if playing {
            renderer.swap_buffers(present::Redraw::Fading);
        }
        playing
    }
}

#[cfg(test)]
#[path = "legacy_tests.rs"]
mod tests;
