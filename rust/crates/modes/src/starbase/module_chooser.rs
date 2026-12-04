//! Typed slot classes and the purchasable equipment boundary.

use super::sis_modules::{ModuleType, EMPTY_SLOT};

pub const LAST_PURCHASE_MODULE: ModuleType = ModuleType::AntimissileDefense;

/// Which kind of slot the player is choosing among. The kinds are the four
/// `EMPTY_SLOT + n` values of `MENU_STATE.CurState`, in that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotKind {
    /// `EMPTY_SLOT + 0`: a thruster slot.
    Drive,
    /// `EMPTY_SLOT + 1`: a turning jet slot.
    Jet,
    /// `EMPTY_SLOT + 2`: a module slot.
    Module,
    /// `EMPTY_SLOT + 3`: a lander berth.
    Lander,
}

impl SlotKind {
    /// The byte an empty slot of this kind holds, which is also the
    /// `CurState` value while the player chooses among these slots.
    #[must_use]
    pub const fn empty_piece(self) -> u8 {
        EMPTY_SLOT
            + match self {
                SlotKind::Drive => 0,
                SlotKind::Jet => 1,
                SlotKind::Module => 2,
                SlotKind::Lander => 3,
            }
    }

    /// The kind of slot a purchasable piece goes into: the `switch` on
    /// `CurState` in `DoInstallModule`.
    #[must_use]
    pub const fn holding(piece: ModuleType) -> Self {
        match piece {
            ModuleType::PlanetLander => SlotKind::Lander,
            ModuleType::FusionThruster => SlotKind::Drive,
            ModuleType::TurningJets => SlotKind::Jet,
            _ => SlotKind::Module,
        }
    }

    pub(crate) const fn first_offer(self) -> ModuleType {
        match self {
            Self::Drive => ModuleType::FusionThruster,
            Self::Jet => ModuleType::TurningJets,
            Self::Module => ModuleType::CrewPod,
            Self::Lander => ModuleType::PlanetLander,
        }
    }

    pub(crate) const fn turn(self, up: bool, bomb: bool) -> Self {
        match (self, up) {
            (Self::Drive, true) => {
                if bomb {
                    Self::Module
                } else {
                    Self::Lander
                }
            }
            (Self::Jet, true) => Self::Drive,
            (Self::Module, true) => Self::Jet,
            (Self::Lander, true) => Self::Module,
            (Self::Drive, false) => Self::Jet,
            (Self::Jet, false) => Self::Module,
            (Self::Module, false) => {
                if bomb {
                    Self::Drive
                } else {
                    Self::Lander
                }
            }
            (Self::Lander, false) => Self::Drive,
        }
    }

    pub(crate) const fn range(self, bomb: bool) -> (i16, i16) {
        use super::ids::{MAX_LANDERS, NUM_BOMB_MODULES, NUM_DRIVE_SLOTS, NUM_JET_SLOTS};
        match self {
            Self::Drive => (0, NUM_DRIVE_SLOTS as i16 - 1),
            Self::Jet => (0, NUM_JET_SLOTS as i16 - 1),
            Self::Module => (
                if bomb { NUM_BOMB_MODULES as i16 } else { 0 },
                super::sis_modules::NUM_MODULE_SLOTS as i16 - 1,
            ),
            Self::Lander => (0, MAX_LANDERS as i16 - 1),
        }
    }

    pub(crate) fn flash_rect(self, item: i16) -> uqm_engine::graphics::geometry::Rect {
        use super::ids::*;
        use uqm_engine::graphics::geometry::{Extent, Point, Rect};
        let (x, y, (width, height), pitch) = match self {
            Self::Drive => (
                DRIVE_TOP.x,
                DRIVE_TOP.y,
                DRIVE_FLASH_SIZE,
                SHIP_PIECE_OFFSET,
            ),
            Self::Jet => (JET_TOP.x, JET_TOP.y, JET_FLASH_SIZE, SHIP_PIECE_OFFSET),
            Self::Module => (
                MODULE_TOP.x,
                MODULE_TOP.y,
                MODULE_FLASH_SIZE,
                SHIP_PIECE_OFFSET,
            ),
            Self::Lander => (LANDER_X, LANDER_Y, LANDER_FLASH_SIZE, LANDER_WIDTH),
        };
        Rect {
            corner: Point {
                x: x - 1 + pitch * item,
                y: y - 1,
            },
            extent: Extent { width, height },
        }
    }
}
