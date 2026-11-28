// Game State Management
// Provides safe Rust wrappers around the serialized game-state bitfield.

mod schema;
pub use schema::{lookup_game_state_bits, native_bits, GAME_STATE_FIELDS, STATE_KEYS};

pub use super::StoryKey;
pub use uqm_save::NUM_GAME_STATE_BYTES;
pub const NUM_GAME_STATE_BITS: usize = 1238;

fn assert_raw_bit_range(state_len: usize, start_bit: usize, end_bit: usize) {
    assert!(end_bit >= start_bit);
    assert!((end_bit - start_bit + 1) <= 8);
    assert!(end_bit < state_len * 8);
}

pub fn get_state_bits_raw(state: &[u8], start_bit: usize, end_bit: usize) -> u8 {
    assert_raw_bit_range(state.len(), start_bit, end_bit);

    let start_byte = start_bit >> 3;
    let end_byte = end_bit >> 3;
    let start_offset = start_bit & 7;
    let bit_width = end_bit - start_bit + 1;
    let mask = if bit_width == 8 {
        0xFFu8
    } else {
        (1u8 << bit_width) - 1
    };

    if start_byte == end_byte {
        (state[start_byte] >> start_offset) & mask
    } else {
        let low = state[start_byte] >> start_offset;
        let high_bit_count = (end_bit & 7) + 1;
        let high_mask = if high_bit_count == 8 {
            0xFFu8
        } else {
            (1u8 << high_bit_count) - 1
        };
        let high = state[end_byte] & high_mask;

        (low | (high << (end_bit - start_bit - (end_bit & 7)))) & mask
    }
}

pub fn set_state_bits_raw(state: &mut [u8], start_bit: usize, end_bit: usize, value: u8) {
    assert_raw_bit_range(state.len(), start_bit, end_bit);

    let bit_width = end_bit - start_bit + 1;
    if bit_width < 8 {
        let max_value = (1u8 << bit_width) - 1;
        assert!(
            value <= max_value,
            "Value {} exceeds bitfield width {} bits",
            value,
            bit_width
        );
    }

    let start_byte = start_bit >> 3;
    let end_byte = end_bit >> 3;
    let start_offset = start_bit & 7;
    let mask_u16 = ((1u16 << bit_width) - 1) << start_offset;
    let mask = (mask_u16 & 0xFF) as u8;

    state[start_byte] &= !mask;
    state[start_byte] |= (value << start_offset) & mask;

    if start_byte < end_byte {
        let high_bit_count = (end_bit & 7) + 1;
        let high_mask = if high_bit_count == 8 {
            0xFFu8
        } else {
            (1u8 << high_bit_count) - 1
        };
        let high_shift = end_bit - start_bit - (end_bit & 7);

        state[end_byte] &= !high_mask;
        state[end_byte] |= (value >> high_shift) & high_mask;
    }
}

pub fn get_state_32_raw(state: &[u8], start_bit: usize) -> u32 {
    assert!(start_bit + 31 < state.len() * 8);

    let mut result: u32 = 0;
    for i in 0..4 {
        let byte_val = get_state_bits_raw(state, start_bit + (i * 8), start_bit + (i * 8) + 7);
        result |= (byte_val as u32) << (i * 8);
    }
    result
}

pub fn set_state_32_raw(state: &mut [u8], start_bit: usize, value: u32) {
    assert!(start_bit + 31 < state.len() * 8);

    let mut v = value;
    for i in 0..4 {
        set_state_bits_raw(
            state,
            start_bit + (i * 8),
            start_bit + (i * 8) + 7,
            (v & 0xFF) as u8,
        );
        v >>= 8;
    }
}

pub fn copy_state_bits_raw(dest: &mut [u8], target: usize, src: &[u8], begin: usize, end: usize) {
    assert!(begin <= end);
    if begin == end {
        return;
    }

    assert!(end < src.len() * 8);
    assert!(target + (end - begin) < dest.len() * 8);

    let mut begin = begin;
    let mut target = target;

    while begin < end {
        let mut delta = 7;
        if begin + delta > end {
            delta = end - begin;
        }
        let value = get_state_bits_raw(src, begin, begin + delta);
        set_state_bits_raw(dest, target, target + delta, value);
        begin += 8;
        target += 8;
    }
}

mod storage;
pub use storage::{StoryState, StoryWordKey};

/// Campaign story storage has not yet been admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStateOwnerError {
    NotInitialized,
}
impl std::fmt::Display for GameStateOwnerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("campaign story is not initialized")
    }
}
impl std::error::Error for GameStateOwnerError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generated_layout_matches_c_header() {
        assert_eq!(NUM_GAME_STATE_BITS, 1238);
        assert_eq!(NUM_GAME_STATE_BYTES, 155);
        assert_eq!(
            StoryKey::from_name("SHOFIXTI_VISITS").map(|key| (key.start(), key.end())),
            Some((0, 2))
        );
        assert_eq!(
            StoryKey::from_name("SHOFIXTI_RECRUITED").map(|key| (key.start(), key.end())),
            Some((12, 12))
        );
        assert_eq!(
            StoryKey::from_name("SPATHI_VISITS").map(|key| (key.start(), key.end())),
            Some((18, 20))
        );
    }

    #[test]
    fn test_raw_helpers_operate_on_plain_byte_buffers() {
        let mut bytes = [0u8; NUM_GAME_STATE_BYTES];

        set_state_bits_raw(&mut bytes, 0, 2, 0b101);
        set_state_bits_raw(&mut bytes, 12, 12, 1);
        set_state_32_raw(&mut bytes, 32, 0xDEADBEEF);

        assert_eq!(get_state_bits_raw(&bytes, 0, 2), 0b101);
        assert_eq!(get_state_bits_raw(&bytes, 12, 12), 1);
        assert_eq!(get_state_32_raw(&bytes, 32), 0xDEADBEEF);
    }

    #[test]
    fn test_copy_state_bits_raw_matches_c_helper_semantics() {
        let mut src = [0u8; NUM_GAME_STATE_BYTES];
        let mut dest = [0u8; NUM_GAME_STATE_BYTES];

        set_state_bits_raw(&mut src, 0, 7, 0xAB);
        set_state_bits_raw(&mut src, 8, 15, 0xCD);

        copy_state_bits_raw(&mut dest, 32, &src, 0, 15);
        copy_state_bits_raw(&mut dest, 80, &src, 0, 0);

        assert_eq!(get_state_bits_raw(&dest, 32, 39), 0xAB);
        assert_eq!(get_state_bits_raw(&dest, 40, 47), 0xCD);
        assert_eq!(get_state_bits_raw(&dest, 80, 80), 0);
    }

    #[test]
    fn test_new_game_state() {
        let state = StoryState::new();
        assert_eq!(state.packed().len(), NUM_GAME_STATE_BYTES);
        assert_eq!(state.packed().iter().filter(|&&b| b != 0).count(), 0);
    }

    #[test]
    fn test_get_set_state_single_bit() {
        let mut state = StoryState::new();

        state.set(crate::StoryKey::new(0, 0), 1);
        assert_eq!(state.get(crate::StoryKey::new(0, 0)), 1);
        assert_eq!(state.packed()[0], 0b00000001);

        state.set(crate::StoryKey::new(7, 7), 1);
        assert_eq!(state.get(crate::StoryKey::new(7, 7)), 1);
        assert_eq!(state.packed()[0], 0b10000001);

        state.set(crate::StoryKey::new(0, 0), 0);
        assert_eq!(state.get(crate::StoryKey::new(0, 0)), 0);
        assert_eq!(state.packed()[0], 0b10000000);
    }

    #[test]
    fn test_get_set_state_multi_bits() {
        let mut state = StoryState::new();

        state.set(crate::StoryKey::new(0, 3), 0b1101);
        assert_eq!(state.get(crate::StoryKey::new(0, 3)), 0b1101);
        assert_eq!(state.packed()[0], 0b1101);

        state.set(crate::StoryKey::new(5, 7), 0b101);
        assert_eq!(state.get(crate::StoryKey::new(5, 7)), 0b101);
        assert_eq!(state.packed()[0], 0b10101101);
    }

    #[test]
    fn test_get_set_state_cross_byte() {
        let mut state = StoryState::new();

        let value = 0b1101;
        state.set(crate::StoryKey::new(6, 9), value);

        assert_eq!(state.get(crate::StoryKey::new(6, 9)), value);
        assert_eq!(state.packed()[0] & 0b11000000, 0b01000000);
        assert_eq!(state.packed()[1] & 0b00000011, 0b00000011);
    }

    #[test]
    fn test_get_state_32() {
        let mut state = StoryState::new();

        state.set_word(StoryWordKey::new(0), 0xDEADBEEF);
        assert_eq!(state.word(StoryWordKey::new(0)), 0xDEADBEEF);

        state.set_word(StoryWordKey::new(64), 0xCAFEBABE);
        assert_eq!(state.word(StoryWordKey::new(64)), 0xCAFEBABE);
    }

    #[test]
    fn test_copy_state() {
        let mut src = StoryState::new();
        let mut dest = StoryState::new();

        src.set(crate::StoryKey::new(0, 7), 0xAB);
        src.set(crate::StoryKey::new(8, 15), 0xCD);

        let mut bytes = dest.packed();
        copy_state_bits_raw(&mut bytes, 32, &src.packed(), 0, 15);
        dest = StoryState::from_bytes(&bytes);

        assert_eq!(dest.get(crate::StoryKey::new(32, 39)), 0xAB);
        assert_eq!(dest.get(crate::StoryKey::new(40, 47)), 0xCD);
    }

    #[test]
    fn test_reset() {
        let mut state = StoryState::new();
        state.set(crate::StoryKey::new(0, 7), 0xFF);
        state.set(crate::StoryKey::new(100, 107), 0xFF);

        state.reset();

        assert_eq!(state.packed().iter().filter(|&&b| b != 0).count(), 0);
    }

    #[test]
    fn test_default() {
        let state: StoryState = Default::default();
        assert_eq!(state.packed().len(), NUM_GAME_STATE_BYTES);
    }

    #[test]
    fn test_clone() {
        let mut state1 = StoryState::new();
        state1.set(crate::StoryKey::new(0, 7), 0xAB);
        state1.set(crate::StoryKey::new(100, 103), 0x0D);

        let state2 = state1.clone();

        assert_eq!(state2.get(crate::StoryKey::new(0, 7)), 0xAB);
        assert_eq!(state2.get(crate::StoryKey::new(100, 103)), 0x0D);
    }

    #[test]
    #[should_panic(expected = "Value 15 exceeds bitfield width 3 bits")]
    fn test_set_state_value_too_large() {
        let mut state = StoryState::new();
        state.set(crate::StoryKey::new(0, 2), 0b1111);
    }

    #[test]
    fn test_multiple_non_overlapping_sets() {
        let mut state = StoryState::new();

        state.set(crate::StoryKey::new(0, 2), 0b101);
        state.set(crate::StoryKey::new(3, 5), 0b110);
        state.set(crate::StoryKey::new(6, 7), 0b11);

        assert_eq!(state.get(crate::StoryKey::new(0, 2)), 0b101);
        assert_eq!(state.get(crate::StoryKey::new(3, 5)), 0b110);
        assert_eq!(state.get(crate::StoryKey::new(6, 7)), 0b11);
        assert_eq!(state.packed()[0], 0b11110101);
    }
}
