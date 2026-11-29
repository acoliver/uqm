// Element flags and battle constants
// @plan PLAN-20260320-BATTLE.P04
// @requirement REQ-BAT-001 through REQ-BAT-042 — Element type, flags, constants

use bitflags::bitflags;

// ---------------------------------------------------------------------------
// Element State Flags
// ---------------------------------------------------------------------------

bitflags! {
    /// Element state flags matching C ELEMENT_FLAGS from element.h
    /// These flags control element lifecycle, collision behavior, and processing.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ElementFlags: u16 {
        const PLAYER_SHIP       = 1 << 2;  // REQ-BAT-014
        const APPEARING         = 1 << 3;  // REQ-BAT-007
        const DISAPPEARING      = 1 << 4;  // REQ-BAT-008
        const CHANGING          = 1 << 5;  // REQ-BAT-015
        const NONSOLID          = 1 << 6;  // REQ-BAT-010
        const COLLISION         = 1 << 7;  // REQ-BAT-009
        const IGNORE_SIMILAR    = 1 << 8;  // REQ-BAT-011
        const DEFY_PHYSICS      = 1 << 9;  // REQ-BAT-016
        const FINITE_LIFE       = 1 << 10; // REQ-BAT-012
        const PRE_PROCESS       = 1 << 11; // REQ-BAT-017
        const POST_PROCESS      = 1 << 12; // REQ-BAT-018
        const IGNORE_VELOCITY   = 1 << 13; // REQ-BAT-019
        const CREW_OBJECT       = 1 << 14; // REQ-BAT-020
        const BACKGROUND_OBJECT = 1 << 15; // REQ-BAT-013
    }
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// REQ-BAT-039: Standard persistent element life span
pub const NORMAL_LIFE: u16 = 1;

/// REQ-BAT-040: Maximum crew and energy capacity
pub const MAX_CREW_SIZE: u8 = 42;
pub const MAX_ENERGY_SIZE: u8 = 42;

/// REQ-BAT-041: Maximum ship mass
pub const MAX_SHIP_MASS: u8 = 10;

/// REQ-BAT-041: Gravity mass threshold (mass_points >= 100)
/// GRAVITY_MASS(m) = (m > MAX_SHIP_MASS * 10)
pub const fn gravity_mass(mass_points: u8) -> bool {
    (mass_points as u16) > (MAX_SHIP_MASS as u16) * 10
}

/// REQ-BAT-042: Gravity pull distance threshold (display coordinates)
pub const GRAVITY_THRESHOLD: u8 = 255;

/// Neutral player number
pub const NEUTRAL_PLAYER_NUM: i16 = -1;

// For backward compatibility with code that uses raw flag bits
pub const PLAYER_SHIP: u16 = ElementFlags::PLAYER_SHIP.bits();
pub const APPEARING: u16 = ElementFlags::APPEARING.bits();
pub const DISAPPEARING: u16 = ElementFlags::DISAPPEARING.bits();
pub const CHANGING: u16 = ElementFlags::CHANGING.bits();
pub const NONSOLID: u16 = ElementFlags::NONSOLID.bits();
pub const COLLISION_FLAG: u16 = ElementFlags::COLLISION.bits();
pub const IGNORE_SIMILAR: u16 = ElementFlags::IGNORE_SIMILAR.bits();
pub const DEFY_PHYSICS: u16 = ElementFlags::DEFY_PHYSICS.bits();
pub const FINITE_LIFE: u16 = ElementFlags::FINITE_LIFE.bits();
pub const PRE_PROCESS: u16 = ElementFlags::PRE_PROCESS.bits();
pub const POST_PROCESS: u16 = ElementFlags::POST_PROCESS.bits();
pub const IGNORE_VELOCITY: u16 = ElementFlags::IGNORE_VELOCITY.bits();
pub const CREW_OBJECT: u16 = ElementFlags::CREW_OBJECT.bits();
pub const BACKGROUND_OBJECT: u16 = ElementFlags::BACKGROUND_OBJECT.bits();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_flags_is_u16() {
        assert_eq!(std::mem::size_of::<ElementFlags>(), 2);
    }

    #[test]
    fn element_flags_bit_positions() {
        assert_eq!(ElementFlags::PLAYER_SHIP.bits(), 1 << 2);
        assert_eq!(ElementFlags::APPEARING.bits(), 1 << 3);
        assert_eq!(ElementFlags::DISAPPEARING.bits(), 1 << 4);
        assert_eq!(ElementFlags::CHANGING.bits(), 1 << 5);
        assert_eq!(ElementFlags::NONSOLID.bits(), 1 << 6);
        assert_eq!(ElementFlags::COLLISION.bits(), 1 << 7);
        assert_eq!(ElementFlags::IGNORE_SIMILAR.bits(), 1 << 8);
        assert_eq!(ElementFlags::DEFY_PHYSICS.bits(), 1 << 9);
        assert_eq!(ElementFlags::FINITE_LIFE.bits(), 1 << 10);
        assert_eq!(ElementFlags::PRE_PROCESS.bits(), 1 << 11);
        assert_eq!(ElementFlags::POST_PROCESS.bits(), 1 << 12);
        assert_eq!(ElementFlags::IGNORE_VELOCITY.bits(), 1 << 13);
        assert_eq!(ElementFlags::CREW_OBJECT.bits(), 1 << 14);
        assert_eq!(ElementFlags::BACKGROUND_OBJECT.bits(), 1 << 15);
    }

    #[test]
    fn constants_match_c() {
        assert_eq!(NORMAL_LIFE, 1);
        assert_eq!(MAX_CREW_SIZE, 42);
        assert_eq!(MAX_ENERGY_SIZE, 42);
        assert_eq!(MAX_SHIP_MASS, 10);
        assert_eq!(GRAVITY_THRESHOLD, 255);
        assert_eq!(NEUTRAL_PLAYER_NUM, -1);
    }

    #[test]
    fn gravity_mass_threshold() {
        assert!(!gravity_mass(0));
        assert!(!gravity_mass(MAX_SHIP_MASS));
        assert!(!gravity_mass(MAX_SHIP_MASS * 10)); // 100 is NOT gravity mass
        assert!(gravity_mass(MAX_SHIP_MASS * 10 + 1)); // 101 IS gravity mass
        assert!(gravity_mass(255));
    }
}
