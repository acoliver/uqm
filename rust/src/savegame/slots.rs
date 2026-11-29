//! Save slot storage through the Files port; a failed write keeps the old slot.

use std::path::Path;

use super::decode::{decode_save_from, decode_summary_from};
use super::encode::encode_save;
use super::error::{SlotError, WriteStage};
use super::types::{SaveFile, Summary, MAX_SAVED_GAMES};
use uqm_engine::host::{FileStream, Files, ReplaceError, ReplaceStage};

/// What one slot holds, as the slot list needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotState {
    /// No save file of either generation exists.
    Empty,
    Occupied(Summary),
    /// A file exists but cannot be used; the error says why.
    Unreadable(SlotError),
}

/// The 50 save slots of one save directory.
pub struct SaveSlots<'a> {
    files: &'a dyn Files,
}

impl<'a> SaveSlots<'a> {
    pub fn new(files: &'a dyn Files) -> Self {
        Self { files }
    }

    /// `uqmsave.%02u` (save.c:765).
    pub fn file_name(slot: usize) -> Result<String, SlotError> {
        check_slot(slot)?;
        Ok(format!("uqmsave.{slot:02}"))
    }

    /// The pre-UMS name `LoadLegacyGame` looks for (load_legacy.c:624).
    fn legacy_file_name(slot: usize) -> String {
        format!("starcon2.{slot:02}")
    }

    /// Stage and finish the whole file next to the slot, then replace the
    /// slot with it. Any failure leaves the previous slot file as it was.
    pub fn write(&self, slot: usize, save: &SaveFile) -> Result<(), SlotError> {
        let name = Self::file_name(slot)?;
        let bytes = encode_save(save).map_err(|error| SlotError::Encode { slot, error })?;
        let path = Path::new(&name);
        if self.is_directory(path) {
            return Err(SlotError::IsDirectory { slot });
        }
        self.files
            .replace(path, &bytes)
            .map_err(|error| write_failed(slot, &error))
    }

    /// Read and decode a whole save.
    pub fn read(&self, slot: usize) -> Result<SaveFile, SlotError> {
        let (mut stream, len) = self.open_for_read(slot)?;
        decode_save_from(&mut stream, len).map_err(|error| SlotError::Format { slot, error })
    }

    /// Read only the summary, without touching the rest of the file.
    pub fn read_summary(&self, slot: usize) -> Result<Summary, SlotError> {
        let (mut stream, len) = self.open_for_read(slot)?;
        decode_summary_from(&mut stream, len).map_err(|error| SlotError::Format { slot, error })
    }

    /// The summary of every slot, in slot order.
    pub fn read_summaries(&self) -> Vec<SlotState> {
        (0..MAX_SAVED_GAMES)
            .map(|slot| match self.read_summary(slot) {
                Ok(summary) => SlotState::Occupied(summary),
                Err(SlotError::Missing { .. }) => SlotState::Empty,
                Err(error) => SlotState::Unreadable(error),
            })
            .collect()
    }

    fn open_for_read(&self, slot: usize) -> Result<(FileStream, u64), SlotError> {
        let name = Self::file_name(slot)?;
        let path = Path::new(&name);
        if self.is_directory(path) {
            return Err(SlotError::IsDirectory { slot });
        }
        let Ok(stream) = self.files.open_read(path) else {
            let legacy = Self::legacy_file_name(slot);
            return Err(if self.files.open_read(Path::new(&legacy)).is_ok() {
                SlotError::LegacyFormatUnsupported { slot }
            } else {
                SlotError::Missing { slot }
            });
        };
        let len = stream.len().map_err(|_| SlotError::OpenFailed { slot })?;
        Ok((stream, len))
    }

    fn is_directory(&self, path: &Path) -> bool {
        self.files.stat(path).is_ok_and(|stat| stat.is_dir)
    }

    pub(super) fn open_legacy(&self, slot: u16) -> std::io::Result<FileStream> {
        let name = Self::legacy_file_name(usize::from(slot));
        let path = Path::new(&name);
        if self.is_directory(path) {
            return Err(std::io::ErrorKind::IsADirectory.into());
        }
        self.files.open_read(path)
    }
}

fn write_failed(slot: usize, error: &ReplaceError) -> SlotError {
    SlotError::WriteFailed {
        slot,
        stage: match error.stage {
            ReplaceStage::Open => WriteStage::Open,
            ReplaceStage::Write => WriteStage::Write,
            ReplaceStage::Finish => WriteStage::Finish,
            ReplaceStage::Rename => WriteStage::Replace,
        },
        cause: error.source.kind(),
        cleanup: error.cleanup.as_ref().map(std::io::Error::kind),
    }
}

fn check_slot(slot: usize) -> Result<(), SlotError> {
    if slot < MAX_SAVED_GAMES {
        Ok(())
    } else {
        Err(SlotError::OutOfRange { slot })
    }
}
