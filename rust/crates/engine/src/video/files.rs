//! Video components loaded through the supplied virtual filesystem.
use super::decoder::DukVideoDecoder;
use crate::host::Files;
use crate::resource::FileError;
use std::path::Path;

pub(super) fn read(files: &dyn Files, filename: &str) -> Result<Vec<u8>, FileError> {
    let data = files
        .read(Path::new(filename))
        .or_else(|_| files.read(Path::new(&format!("/{filename}"))))
        .map_err(|error| FileError::at(filename, error))?;
    if data.is_empty() {
        return Err(FileError::invalid(filename, "empty video component"));
    }
    Ok(data)
}

/// One read of each component feeds independent picture and audio cursors.
pub(super) struct Components {
    pub duk: std::sync::Arc<[u8]>,
    pub frm: Vec<u8>,
    hdr: Vec<u8>,
    tbl: Vec<u8>,
}

impl Components {
    pub fn read(files: &dyn Files, filename: &str) -> Result<Self, FileError> {
        let basename = filename.trim_end_matches(".duk");
        Ok(Self {
            duk: read(files, &format!("{basename}.duk"))?.into(),
            frm: read(files, &format!("{basename}.frm"))?,
            hdr: read(files, &format!("{basename}.hdr"))?,
            tbl: read(files, &format!("{basename}.tbl"))?,
        })
    }

    pub fn picture(&self, filename: &str) -> Result<DukVideoDecoder, FileError> {
        DukVideoDecoder::open_shared_data(&self.hdr, &self.tbl, &self.frm, self.duk.clone())
            .map_err(|error| FileError::at(filename, error))
    }
}

#[cfg(test)]
fn open(files: &dyn Files, filename: &str) -> Result<DukVideoDecoder, FileError> {
    Components::read(files, filename)?.picture(filename)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{FileStat, FileStream};
    use std::{cell::RefCell, collections::BTreeMap, io, path::PathBuf};

    #[derive(Default)]
    struct Fixture {
        files: BTreeMap<PathBuf, Vec<u8>>,
        reads: RefCell<Vec<PathBuf>>,
    }
    impl Files for Fixture {
        fn open_read(&self, _: &Path) -> io::Result<FileStream> {
            panic!("unexpected stream")
        }
        fn open_write(&self, _: &Path) -> io::Result<FileStream> {
            panic!("unexpected write")
        }
        fn remove(&self, _: &Path) -> io::Result<()> {
            panic!("unexpected remove")
        }
        fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
            panic!("unexpected rename")
        }
        fn list(&self, _: &Path) -> io::Result<Vec<String>> {
            panic!("unexpected listing")
        }
        fn stat(&self, _: &Path) -> io::Result<FileStat> {
            panic!("unexpected stat")
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.reads.borrow_mut().push(path.to_owned());
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    #[test]
    fn missing_empty_and_non_utf8_paths_preserve_read_and_error_order() {
        let mut fixture = Fixture::default();
        assert!(open(&fixture, "missing.duk").is_err());
        assert_eq!(
            *fixture.reads.borrow(),
            vec![PathBuf::from("missing.duk"), PathBuf::from("/missing.duk")]
        );
        fixture.reads.borrow_mut().clear();
        fixture.files.insert("empty.duk".into(), vec![]);
        fixture.files.insert("/empty.duk".into(), vec![1]);
        assert!(open(&fixture, "empty.duk").is_err());
        assert_eq!(*fixture.reads.borrow(), vec![PathBuf::from("empty.duk")]);
        fixture.reads.borrow_mut().clear();
        assert!(open(&fixture, "\u{fffd}").is_err());
    }

    #[test]
    fn shipped_components_decode_in_original_order_and_bad_header_keeps_its_error() {
        let mut fixture = Fixture::default();
        let source = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .join("../sc2/content/addons/3dovideo/logo");
        for extension in ["duk", "frm", "hdr", "tbl"] {
            let filename = format!("logo.{extension}");
            fixture.files.insert(
                filename.clone().into(),
                std::fs::read(source.join(filename)).unwrap(),
            );
        }
        let components = Components::read(&fixture, "logo.duk").unwrap();
        let mut decoder = components.picture("logo.duk").unwrap();
        let mut other = components.picture("logo.duk").unwrap();
        assert_eq!(decoder.frame_count(), 231);
        let first = decoder.decode_frame(0).unwrap();
        assert!(!first.data.is_empty());
        decoder.decode_frame(100).unwrap();
        assert_eq!(other.current_frame(), 0);
        assert_eq!(other.decode_frame(0).unwrap().data, first.data);
        assert_eq!(decoder.current_frame(), 100);

        use crate::sound::{Decoder, DukAudDecoder};
        let mut audio = DukAudDecoder::new();
        let mut other_audio = DukAudDecoder::new();
        for cursor in [&mut audio, &mut other_audio] {
            cursor
                .open_shared_data(components.duk.clone(), &components.frm)
                .unwrap();
        }
        let mut pcm = [0; 32768];
        let count = audio.decode(&mut pcm).unwrap();
        assert!(count > 0);
        assert!(audio.get_frame() > 0);
        assert_eq!(other_audio.get_frame(), 0);
        assert_eq!(decoder.current_frame(), 100);
        let mut other_pcm = [0; 32768];
        assert_eq!(other_audio.decode(&mut other_pcm).unwrap(), count);
        assert_eq!(&pcm[..count], &other_pcm[..count]);
        assert_eq!(
            *fixture.reads.borrow(),
            ["logo.duk", "logo.frm", "logo.hdr", "logo.tbl"].map(PathBuf::from)
        );
        fixture.files.insert("logo.hdr".into(), vec![0]);
        assert!(matches!(
            open(&fixture, "logo.duk"),
            Err(FileError { source, .. }) if source.downcast_ref::<super::super::VideoError>().is_some_and(|e| matches!(e, super::super::VideoError::BadFile(_)))
        ));
    }
}
