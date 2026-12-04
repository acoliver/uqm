//! Battle control methods and AI rating flags (`intel.h`). The live decisions
//! are in `uqm_engine::battle::cyborg` and `ai_entry`.

pub const HUMAN_CONTROL: u8 = 1 << 0;
/// The computer fights battles.
pub const CYBORG_CONTROL: u8 = 1 << 1;
/// The computer selects ships.
pub const PSYTRON_CONTROL: u8 = 1 << 2;
pub const NETWORK_CONTROL: u8 = 1 << 3;
pub const COMPUTER_CONTROL: u8 = CYBORG_CONTROL | PSYTRON_CONTROL;

pub use uqm_engine::battle::ai_constants::{AWESOME_RATING, GOOD_RATING, STANDARD_RATING};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_methods_and_ratings_keep_their_header_bits() {
        assert_eq!(
            [
                HUMAN_CONTROL,
                CYBORG_CONTROL,
                PSYTRON_CONTROL,
                NETWORK_CONTROL
            ],
            [1, 2, 4, 8]
        );
        assert_eq!(COMPUTER_CONTROL, 6);
        assert_eq!([STANDARD_RATING, GOOD_RATING, AWESOME_RATING], [16, 32, 64]);
    }
}
