//! Application-supplied save operations bound to one retained save directory.
use crate::{battle::Cx, io::Dir, world::generation::SolarSnapshot};
use std::ffi::CStr;
use uqm_save::{Summary, MAX_SAVED_GAMES};

/// What the save picker shows for one slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotPreview {
    /// Neither a current nor a pre-UMS save file exists.
    Empty,
    /// A file exists but its summary cannot be read.
    Unreadable,
    Occupied(Box<Summary>),
}

impl SlotPreview {
    pub fn summary(&self) -> Option<&Summary> {
        match self {
            Self::Occupied(summary) => Some(summary.as_ref()),
            Self::Empty | Self::Unreadable => None,
        }
    }
}

type Describe = fn(&Dir) -> [SlotPreview; MAX_SAVED_GAMES];
type Save = fn(&Dir, &mut Cx<'_>, Option<SolarSnapshot>, u16, &CStr) -> anyhow::Result<Summary>;
type Load = fn(&Dir, &mut Cx<'_>, u16) -> anyhow::Result<()>;

#[derive(Clone)]
pub struct SaveSlots {
    directory: Dir,
    describe: Describe,
    save: Save,
    load: Load,
}

impl SaveSlots {
    pub fn new(directory: Dir, describe: Describe, save: Save, load: Load) -> Self {
        Self {
            directory,
            describe,
            save,
            load,
        }
    }

    pub fn describe(&self) -> [SlotPreview; MAX_SAVED_GAMES] {
        (self.describe)(&self.directory)
    }

    /// Save into `slot`; the summary is the preview of the saved game.
    pub fn save(
        &self,
        cx: &mut Cx<'_>,
        solar: Option<SolarSnapshot>,
        slot: u16,
        name: &CStr,
    ) -> anyhow::Result<Summary> {
        (self.save)(&self.directory, cx, solar, slot, name)
    }

    pub fn load(&self, cx: &mut Cx<'_>, slot: u16) -> anyhow::Result<()> {
        (self.load)(&self.directory, cx, slot)
    }
}

impl crate::Kernel {
    pub fn install_save_slots(&mut self, slots: SaveSlots) {
        self.services.save_slots = Some(slots);
    }

    pub fn clear_save_slots(&mut self) {
        self.services.save_slots = None;
    }

    pub fn save_slots(&self) -> SaveSlots {
        self.services
            .save_slots
            .clone()
            .unwrap_or_else(|| panic!("save slots were not installed"))
    }
}
