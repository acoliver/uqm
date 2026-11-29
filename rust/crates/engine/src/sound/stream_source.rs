//! Immutable encoded stream data, reopened into one decoder cursor per play.
use super::{
    decoder::{DecodeResult, Decoder},
    types::{AudioResult, SoundSample},
};
use parking_lot::Mutex;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Ogg,
    Wav,
    Mod,
    Aiff,
}

impl Kind {
    pub(super) fn of(ext: &str) -> Option<Self> {
        match ext {
            "ogg" => Some(Self::Ogg),
            "wav" => Some(Self::Wav),
            "mod" => Some(Self::Mod),
            "aif" | "aiff" => Some(Self::Aiff),
            _ => {
                eprintln!("Kind::of: unknown ext '{ext}'");
                None
            }
        }
    }

    pub(super) fn open(self, data: &[u8], name: &str) -> DecodeResult<Box<dyn Decoder>> {
        macro_rules! open {
            ($decoder:expr) => {{
                let mut decoder = $decoder;
                decoder.init();
                decoder.open_from_bytes(data, name)?;
                Ok(Box::new(decoder))
            }};
        }
        match self {
            Self::Ogg => open!(super::ogg::OggDecoder::new()),
            Self::Wav => open!(super::wav::WavDecoder::new()),
            Self::Mod => open!(super::mod_decoder::ModDecoder::new()),
            Self::Aiff => open!(super::aiff::AiffDecoder::new()),
        }
    }
}

enum Input {
    Encoded {
        kind: Kind,
        data: Arc<[u8]>,
        name: String,
    },
    #[cfg(any(test, feature = "test-support"))]
    Silence(f32),
}

pub struct StreamSource {
    input: Input,
}

impl StreamSource {
    pub(super) fn encoded(kind: Kind, data: Vec<u8>, name: &str) -> DecodeResult<Self> {
        kind.open(&data, name)?;
        Ok(Self {
            input: Input::Encoded {
                kind,
                data: data.into(),
                name: name.to_owned(),
            },
        })
    }

    pub(super) fn cursor(&self, source_index: usize) -> AudioResult<Arc<Mutex<SoundSample>>> {
        let decoder = match &self.input {
            Input::Encoded { kind, data, name } => kind.open(data, name)?,
            #[cfg(any(test, feature = "test-support"))]
            Input::Silence(duration) => {
                let mut decoder = super::null::NullDecoder::with_duration(*duration);
                assert!(decoder.init());
                Box::new(decoder) as Box<dyn Decoder>
            }
        };
        super::stream::create_stream_cursor(decoder, source_index)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn silence(duration: f32) -> Self {
        Self {
            input: Input::Silence(duration),
        }
    }
}
