use crate::sound::mixer::{native, source::mixer_get_source};

/// Device-owned cursors and preallocated handoff queues. The callback consumes
/// exactly its requested samples, never a speculative mixer block.
pub(super) struct MixerPump {
    voices: Vec<native::Voice>,
    left: bool,
}

impl MixerPump {
    pub(super) fn prepare(handles: &[usize]) -> (Vec<native::NativeSource>, Self) {
        let (controls, voices) = handles.iter().map(|_| native::voice()).unzip();
        (controls, Self { voices, left: true })
    }

    pub(super) fn attach(handles: &[usize], controls: Vec<native::NativeSource>) {
        for (&handle, control) in handles.iter().zip(controls) {
            let source =
                mixer_get_source(handle).unwrap_or_else(|| panic!("output source missing"));
            let mut source = source.lock();
            assert!(source.native.is_none(), "output source already acquired");
            source.native = Some(control);
            let gain = source.gain;
            native::command(&mut source, native::Operation::Gain(gain));
        }
    }

    pub(super) fn fill(&mut self, output: &mut [f32]) {
        for voice in &mut self.voices {
            voice.commands();
        }
        for sample in output {
            let mixed: f32 = self
                .voices
                .iter_mut()
                .map(|voice| voice.sample(self.left))
                .sum();
            *sample = (mixed.clamp(-32768.0, 32767.0) as i32) as f32 / 32768.0;
            self.left = !self.left;
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod volume_tests;
