//! Bounded directory evidence and durable controller publication.

use std::io;
use std::path::{Component, Path, PathBuf};
#[cfg(unix)]
use uqm_rust::automation::artifact::ArtifactDirectory;
use uqm_rust::automation::{
    native_window::{native_artifact_inventory, read_physical_relative_regular_nofollow_bounded},
    NativeRetainedInput,
};

fn invalid(detail: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, detail)
}

/// A bundle path must stay inside the bundle: relative, normalized, no `..`.
pub(crate) fn bundle_path(root: &Path, relative: &str) -> io::Result<PathBuf> {
    if relative.contains('\\')
        || relative
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || Path::new(relative)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(invalid("bundle path is not a normalized relative path"));
    }
    Ok(root.join(relative))
}

pub(crate) fn read_regular_relative(root: &Path, relative: &str) -> io::Result<Vec<u8>> {
    let relative = bundle_path(Path::new(""), relative)?;
    read_physical_relative_regular_nofollow_bounded(root, &relative, limits().member_bytes)
}

fn limits() -> uqm_rust::automation::native_window::NativeInventoryLimits {
    crate::native_config::runtime_contract().inventory_limits
}

pub(crate) fn inventory(root: &Path) -> io::Result<Vec<NativeRetainedInput>> {
    native_artifact_inventory(root, limits())
        .map_err(|error| io::Error::other(format!("inventory {}: {error:?}", root.display())))
}

/// Admitted member identities, without retaining their payloads. Each payload
/// read opens a no-follow descriptor and must match the admitted length and hash.
pub(crate) struct EvidenceReader {
    #[cfg(unix)]
    directory: ArtifactDirectory,
    #[cfg(not(unix))]
    root: PathBuf,
    files: Vec<NativeRetainedInput>,
}

impl EvidenceReader {
    pub(crate) fn open_native(root: &Path) -> io::Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            directory: ArtifactDirectory::open(root)?,
            #[cfg(not(unix))]
            root: root.to_path_buf(),
            files: inventory(root)?,
        })
    }

    pub(crate) fn identity(&self, relative: &str) -> io::Result<&NativeRetainedInput> {
        self.files
            .binary_search_by(|file| file.relative_path.as_str().cmp(relative))
            .map(|index| &self.files[index])
            .map_err(|_| io::Error::from(io::ErrorKind::NotFound))
    }

    pub(crate) fn read(&self, relative: &str) -> io::Result<Vec<u8>> {
        let expected = self.identity(relative)?;
        let relative_path = bundle_path(Path::new(""), relative)?;
        #[cfg(unix)]
        let bytes = self.directory.read(&relative_path, expected.byte_length)?;
        #[cfg(not(unix))]
        let bytes = read_physical_relative_regular_nofollow_bounded(
            &self.root,
            &relative_path,
            expected.byte_length,
        )?;
        if bytes.len() as u64 != expected.byte_length
            || crate::hex_sha256(&bytes) != expected.sha256
        {
            return Err(io::Error::other(format!(
                "bundle member changed: {relative}"
            )));
        }
        Ok(bytes)
    }

    pub(crate) fn files(&self) -> &[NativeRetainedInput] {
        &self.files
    }
}

pub(crate) struct EvidencePublisher {
    root: PathBuf,
}

impl EvidencePublisher {
    pub(crate) fn open(root: &Path) -> io::Result<Self> {
        if !root.is_dir() {
            return Err(invalid("bundle root is not a directory"));
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    /// Write a new file; an existing one is an error.
    pub(crate) fn create(&self, relative: &str, bytes: &[u8]) -> io::Result<()> {
        self.publish(relative, bytes, false)
    }

    /// Replace a file so a reader sees either the old or the new contents.
    pub(crate) fn replace(&self, relative: &str, bytes: &[u8]) -> io::Result<()> {
        self.publish(relative, bytes, true)
    }

    fn publish(&self, relative: &str, bytes: &[u8], replace: bool) -> io::Result<()> {
        use std::io::Write as _;
        let path = bundle_path(&self.root, relative)?;
        let parent = path
            .parent()
            .ok_or_else(|| invalid("bundle member has no parent"))?;
        std::fs::create_dir_all(parent)?;
        let mut staging = tempfile::NamedTempFile::new_in(parent)?;
        staging.write_all(bytes)?;
        staging.as_file().sync_all()?;
        if replace {
            staging.persist(&path)?;
        } else {
            staging.persist_noclobber(&path)?;
        }
        #[cfg(unix)]
        uqm_rust::automation::artifact::sync_directory(parent)?;
        Ok(())
    }

    pub(crate) fn remove(&self, relative: &str) -> io::Result<()> {
        std::fs::remove_file(bundle_path(&self.root, relative)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn refuses_changed_and_grown_members_and_non_normal_aliases() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("evidence");
        fs::write(&path, b"first").unwrap();
        let reader = EvidenceReader::open_native(root.path()).unwrap();
        assert_eq!(reader.read("evidence").unwrap(), b"first");
        for replacement in [b"other".as_slice(), b"longer".as_slice(), b"".as_slice()] {
            fs::write(&path, replacement).unwrap();
            assert!(reader.read("evidence").is_err());
        }
        for alias in ["./evidence", "evidence/", "a//b", "a/../evidence"] {
            assert!(bundle_path(root.path(), alias).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn directory_replacement_does_not_redirect_admitted_reads() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("evidence"), b"first").unwrap();
        let reader = EvidenceReader::open_native(&root).unwrap();
        fs::rename(&root, temporary.path().join("retained")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("evidence"), b"other").unwrap();
        assert_eq!(reader.read("evidence").unwrap(), b"first");
    }

    #[test]
    fn failed_publication_does_not_replace_an_immutable_event() {
        let root = tempfile::tempdir().unwrap();
        let publisher = EvidencePublisher::open(root.path()).unwrap();
        publisher.create("event.json", b"original").unwrap();
        assert!(publisher.create("event.json", b"replacement").is_err());
        assert_eq!(
            fs::read(root.path().join("event.json")).unwrap(),
            b"original"
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
