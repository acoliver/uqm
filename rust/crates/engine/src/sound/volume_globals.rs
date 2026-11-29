//! The sound options chosen on the command line and in the setup menu, and the
//! output gain each category derives from the player's scale.
//!
//! The scales are the only record of the player's category volume. Music fades
//! and ducking change the requested music volume, never the scale; each gain
//! below multiplies the two, as C's `SetMusicVolume` and `SetChannelVolume` do.

use parking_lot::Mutex;

use super::types::MAX_VOLUME;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundOptions {
    pub music_scale: f32,
    pub sfx_scale: f32,
    pub speech_scale: f32,
    /// Sound driver and quality selected on the command line.
    pub driver: i32,
    pub flags: i32,
}

/// Unit scales until startup admits the parsed options.
static OPTIONS: Mutex<SoundOptions> = Mutex::new(SoundOptions {
    music_scale: 1.0,
    sfx_scale: 1.0,
    speech_scale: 1.0,
    driver: 0,
    flags: 0,
});

pub fn sound_options() -> SoundOptions {
    *OPTIONS.lock()
}

pub fn update_sound_options(update: impl FnOnce(&mut SoundOptions)) {
    update(&mut OPTIONS.lock());
}

fn scaled(volume: i32, scale: f32) -> f32 {
    (volume as f32 / MAX_VOLUME as f32) * scale
}

/// Music gain at `volume` (C: `SetMusicVolume`).
pub(super) fn music_gain(volume: i32) -> f32 {
    scaled(volume, sound_options().music_scale)
}

/// Effect gain at `volume` (C: `SetChannelVolume`; `SetSFXVolume` at full volume).
pub(super) fn effect_gain(volume: i32) -> f32 {
    scaled(volume, sound_options().sfx_scale)
}

/// Speech gain (C: `SetSpeechVolume (speechVolumeScale)`).
pub(super) fn speech_gain() -> f32 {
    sound_options().speech_scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_gains_multiply_the_requested_volume_by_the_scale() {
        assert_eq!(scaled(MAX_VOLUME, 0.5), 0.5);
        assert_eq!(scaled(0, 0.5), 0.0);
        assert_eq!(scaled(160, 1.0), 160.0 / 255.0);
        assert_eq!(scaled(127, 0.5), (127.0 / 255.0) * 0.5);
    }
}
