//! Captain-name constants shared by authored content.
//!
//! Escort and captain bookkeeping lives on the game's `World`
//! (`uqm_engine::world::fleet`), which draws names from the game's stream.

/// Number of available captain names.
pub const NUM_CAPTAINS_NAMES: u8 = 16;

/// Offset for captain name indices.
pub const NAME_OFFSET: u8 = 5;
