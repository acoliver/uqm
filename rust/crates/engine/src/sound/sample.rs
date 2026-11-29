//! Decoded effects are immutable data; a channel allocates its own playback cursor.
use super::formats::AudioFormat;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct DecodedSample {
    pub(super) pcm: Arc<[u8]>,
    pub(super) frequency: u32,
    pub(super) format: AudioFormat,
    pub(super) length: f32,
}

impl DecodedSample {
    pub fn new(pcm: Vec<u8>, frequency: u32, format: AudioFormat, length: f32) -> Self {
        assert_ne!(frequency, 0, "decoded sample has a sample rate");
        Self {
            pcm: pcm.into(),
            frequency,
            format,
            length,
        }
    }
}

impl Default for DecodedSample {
    fn default() -> Self {
        Self::new(Vec::new(), 44100, AudioFormat::Stereo16, 0.0)
    }
}
