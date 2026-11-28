/// Mixed samples waiting to be handed to the output device.
#[derive(Default)]
pub(super) struct MixerPump {
    /// Interleaved stereo samples from the last mix.
    buf: Vec<i16>,
    pos: usize,
}

impl MixerPump {
    /// Fill `output` with mixer samples scaled to [-1, 1), mixing 1024
    /// stereo frames at a time.
    pub(super) fn fill(&mut self, output: &mut [f32]) {
        for sample in output {
            if self.pos >= self.buf.len() {
                let mut raw = vec![0u8; 4096];
                let _ = crate::sound::mixer::mix::mixer_mix_channels(&mut raw);
                self.buf = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|bytes| i16::from_le_bytes(*bytes))
                    .collect();
                self.pos = 0;
            }
            *sample = f32::from(self.buf[self.pos]) / 32768.0;
            self.pos += 1;
        }
    }
}
