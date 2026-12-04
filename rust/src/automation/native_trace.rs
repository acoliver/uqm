//! Descriptor-owned, bounded live trace publication before native acknowledgements.

#[cfg(feature = "debug-process")]
use super::native_window::{NativeTracePrefix, NativeWindowProofError, NativeWindowPublication};
use super::trace::OrderedCommit;
#[cfg(feature = "debug-process")]
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
};
use uqm_engine::graphics::presentation_diagnostics::PresentationSample;

pub(super) struct NativeTraceJournal {
    file: File,
    pending: Vec<u8>,
    remaining: u64,
    #[cfg(feature = "debug-process")]
    staged_bytes: u64,
    #[cfg(feature = "debug-process")]
    digest: Sha256,
    last_graphics: Vec<PresentationSample>,
}

impl NativeTraceJournal {
    pub(super) fn create(root: &Path, limit: u64) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join("trace.jsonl"))?;
        Ok(Self {
            file,
            pending: Vec::new(),
            remaining: limit,
            #[cfg(feature = "debug-process")]
            staged_bytes: 0,
            #[cfg(feature = "debug-process")]
            digest: Sha256::new(),
            last_graphics: Vec::new(),
        })
    }

    /// Whether `samples` differ from the previous presentation's, which the
    /// trace already holds. Records that repeat it would cost about 450 bytes
    /// per presentation and cap how long a scenario can run.
    pub(super) fn graphics_changed(&mut self, samples: &[PresentationSample]) -> bool {
        let changed = self.last_graphics != samples;
        if changed {
            self.last_graphics = samples.to_vec();
        }
        changed
    }

    /// Drain ordered records into bounded memory without touching the file.
    pub(super) fn stage(&mut self, commit: &OrderedCommit) -> io::Result<()> {
        commit.publish_all(self)
    }

    /// Bind a presentation to its staged bytes, even if the final suffix is
    /// flushed before that presentation is published during teardown.
    #[cfg(feature = "debug-process")]
    pub(super) fn prefix(&self) -> NativeTracePrefix {
        NativeTracePrefix {
            byte_length: self.staged_bytes,
            sha256: format!("{:x}", self.digest.clone().finalize()),
        }
    }

    /// Publish one batch before a proof boundary is acknowledged. The
    /// controller still syncs the finished trace before hashing it.
    pub(super) fn publish(&mut self, commit: &OrderedCommit) -> io::Result<()> {
        self.stage(commit)?;
        self.file
            .write_all(&self.pending)
            .and_then(|()| self.file.flush())
            .map_err(|error| commit.fail(error))?;
        self.pending.clear();
        Ok(())
    }
}

impl Write for NativeTraceJournal {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other(
                "native trace exhausted its authority byte reservation",
            ));
        }
        self.pending.extend_from_slice(bytes);
        self.remaining -= bytes.len() as u64;
        #[cfg(feature = "debug-process")]
        {
            self.staged_bytes += bytes.len() as u64;
            self.digest.update(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // OrderedCommit flushes after each record; publication owns file I/O.
        Ok(())
    }
}

#[cfg(feature = "debug-process")]
pub(super) fn parse_committed_trace(
    bytes: &[u8],
    publications: &[NativeWindowPublication],
) -> Result<Vec<super::trace::TraceRecord>, NativeWindowProofError> {
    let mut records = Vec::new();
    let mut digest = Sha256::new();
    let mut start = 0;
    for publication in publications {
        let state = &publication.state;
        let Some(prefix) = &state.trace_prefix else {
            continue; // historical v1 receipts used semantic counts alone
        };
        let end =
            usize::try_from(prefix.byte_length).map_err(|_| NativeWindowProofError::Receipt)?;
        let delta = bytes
            .get(start..end)
            .ok_or(NativeWindowProofError::Receipt)?;
        if !delta.is_empty() && !delta.ends_with(b"\n") {
            return Err(NativeWindowProofError::Receipt);
        }
        digest.update(delta);
        append_trace_records(delta, &mut records)?;
        if format!("{:x}", digest.clone().finalize()) != prefix.sha256
            || records.len() as u64 != state.semantic.trace_record_count
        {
            return Err(NativeWindowProofError::Receipt);
        }
        start = end;
    }
    append_trace_records(&bytes[start..], &mut records)?;
    Ok(records)
}

#[cfg(feature = "debug-process")]
fn append_trace_records(
    bytes: &[u8],
    records: &mut Vec<super::trace::TraceRecord>,
) -> Result<(), NativeWindowProofError> {
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let record: super::trace::TraceRecord =
            serde_json::from_slice(line).map_err(|_| NativeWindowProofError::Receipt)?;
        if !record.has_valid_schema() || record.sequence != records.len() as u64 {
            return Err(NativeWindowProofError::Receipt);
        }
        records.push(record);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_file_publication_failure_remains_fatal_after_the_file_is_repaired() {
        let root = tempfile::tempdir().unwrap();
        let commit = OrderedCommit::new();
        let mut journal = NativeTraceJournal::create(root.path(), 4096).unwrap();
        let record = crate::automation::input::input_trace_record(0, 1, 0, 0, 0);
        commit.append(record.clone()).unwrap();
        journal.file = File::open(root.path().join("trace.jsonl")).unwrap();
        let first = journal.publish(&commit).unwrap_err();
        assert!(!journal.pending.is_empty());
        journal.file = OpenOptions::new()
            .write(true)
            .open(root.path().join("trace.jsonl"))
            .unwrap();
        let later = journal.publish(&commit).unwrap_err();
        assert_eq!(first.to_string(), later.to_string());
        assert_eq!(first.kind(), later.kind());
        assert!(commit.append(record).is_err());
        assert!(std::fs::read(root.path().join("trace.jsonl"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn live_prefix_is_readable_before_finalization_and_preserves_sequence() {
        let root = tempfile::tempdir().unwrap();
        let commit = OrderedCommit::new();
        let mut journal = NativeTraceJournal::create(root.path(), 64).unwrap();
        commit.reserve().unwrap().commit_raw("first\n".into());
        journal.publish(&commit).unwrap();
        assert_eq!(
            std::fs::read(root.path().join("trace.jsonl")).unwrap(),
            b"first\n"
        );
        commit.reserve().unwrap().commit_raw("second\n".into());
        journal.publish(&commit).unwrap();
        assert_eq!(
            std::fs::read(root.path().join("trace.jsonl")).unwrap(),
            b"first\nsecond\n"
        );
    }

    #[test]
    fn staging_is_bounded_and_batches_preserve_the_exact_ordered_bytes() {
        let root = tempfile::tempdir().unwrap();
        let commit = OrderedCommit::new();
        let mut journal = NativeTraceJournal::create(root.path(), 4096).unwrap();
        let mut expected = Vec::new();
        for index in 0..100 {
            let line = format!("record:{index}\n");
            expected.extend_from_slice(line.as_bytes());
            commit.reserve().unwrap().commit_raw(line);
            journal.stage(&commit).unwrap();
            if index % 25 == 0 {
                journal.publish(&commit).unwrap();
                assert_eq!(
                    std::fs::read(root.path().join("trace.jsonl")).unwrap(),
                    expected
                );
            }
        }
        assert!(!journal.pending.is_empty());
        journal.publish(&commit).unwrap();
        assert_eq!(
            std::fs::read(root.path().join("trace.jsonl")).unwrap(),
            expected
        );
        assert!(journal.pending.is_empty());
        assert_eq!(journal.remaining, 4096 - expected.len() as u64);
    }

    #[test]
    fn an_unpublished_batch_cannot_exceed_the_trace_reservation() {
        let root = tempfile::tempdir().unwrap();
        let commit = OrderedCommit::new();
        let mut journal = NativeTraceJournal::create(root.path(), 6).unwrap();
        commit.reserve().unwrap().commit_raw("first\n".into());
        journal.stage(&commit).unwrap();
        assert!(std::fs::read(root.path().join("trace.jsonl"))
            .unwrap()
            .is_empty());
        commit.reserve().unwrap().commit_raw("second\n".into());
        assert!(journal.stage(&commit).is_err());
        assert!(commit.has_failed());
        assert_eq!(journal.pending, b"first\n");
    }

    #[test]
    fn collisions_and_exhaustion_do_not_overwrite_or_publish_partial_records() {
        let root = tempfile::tempdir().unwrap();
        let mut journal = NativeTraceJournal::create(root.path(), 6).unwrap();
        assert!(NativeTraceJournal::create(root.path(), 6).is_err());
        let commit = OrderedCommit::new();
        commit.reserve().unwrap().commit_raw("first\n".into());
        journal.publish(&commit).unwrap();
        commit.reserve().unwrap().commit_raw("second\n".into());
        assert!(journal.publish(&commit).is_err());
        assert!(commit.has_failed());
        assert_eq!(
            std::fs::read(root.path().join("trace.jsonl")).unwrap(),
            b"first\n"
        );
    }
}
