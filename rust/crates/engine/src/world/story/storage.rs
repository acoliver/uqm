use super::{NUM_GAME_STATE_BITS, NUM_GAME_STATE_BYTES};
use crate::StoryKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryWordKey {
    start: usize,
}

impl StoryWordKey {
    pub const fn new(start: usize) -> Self {
        assert!(start <= NUM_GAME_STATE_BITS - 32, "invalid story word key");
        Self { start }
    }
}

impl StoryKey {
    pub const fn word(self) -> StoryWordKey {
        StoryWordKey::new(self.start())
    }
}

/// Independent bits keep overlapping byte/word views coherent. Only save and
/// observation boundaries pack them into the historical byte representation.
#[derive(Clone, Debug)]
pub struct StoryState {
    bits: [u8; NUM_GAME_STATE_BYTES * 8],
}

impl StoryState {
    pub fn new() -> Self {
        Self {
            bits: [0; NUM_GAME_STATE_BYTES * 8],
        }
    }

    pub fn get(&self, key: StoryKey) -> u32 {
        self.read(key.start(), key.end() - key.start() + 1)
    }

    pub fn set(&mut self, key: StoryKey, value: u32) {
        let width = key.end() - key.start() + 1;
        assert!(
            value < (1 << width),
            "Value {value} exceeds bitfield width {width} bits"
        );
        self.write(key.start(), width, value);
    }

    pub fn word(&self, key: StoryWordKey) -> u32 {
        self.read(key.start, 32)
    }
    pub fn set_word(&mut self, key: StoryWordKey, value: u32) {
        self.write(key.start, 32, value);
    }

    fn read(&self, start: usize, width: usize) -> u32 {
        self.bits[start..start + width]
            .iter()
            .enumerate()
            .fold(0, |value, (bit, &set)| value | (u32::from(set) << bit))
    }
    fn write(&mut self, start: usize, width: usize, value: u32) {
        for (bit, target) in self.bits[start..start + width].iter_mut().enumerate() {
            *target = ((value >> bit) & 1) as u8;
        }
    }

    pub fn packed(&self) -> [u8; NUM_GAME_STATE_BYTES] {
        let mut bytes = [0; NUM_GAME_STATE_BYTES];
        for (bit, &value) in self.bits.iter().enumerate() {
            bytes[bit / 8] |= value << (bit % 8);
        }
        bytes
    }
    pub fn from_bytes(bytes: &[u8; NUM_GAME_STATE_BYTES]) -> Self {
        let mut state = Self::new();
        for (bit, target) in state.bits.iter_mut().enumerate() {
            *target = (bytes[bit / 8] >> (bit % 8)) & 1;
        }
        state
    }
    pub fn reset(&mut self) {
        self.bits.fill(0);
    }
}
impl Default for StoryState {
    fn default() -> Self {
        Self::new()
    }
}

impl From<StoryWordKey> for StoryKey {
    fn from(key: StoryWordKey) -> Self {
        Self::new(key.start, key.start + 7)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_including_padding_survive_independent_packing() {
        let mut seed = 0x1234_abcd_u32;
        for _ in 0..32 {
            let mut bytes = [0; NUM_GAME_STATE_BYTES];
            for byte in &mut bytes {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *byte = (seed >> 24) as u8;
            }
            let mut story = StoryState::from_bytes(&bytes);
            assert_eq!(story.packed(), bytes);
            let key = crate::StoryKey::MELNORME0_GRPOFFS0.word();
            story.set_word(key, 0x7856_3412);
            let mut expected = bytes;
            super::super::set_state_32_raw(
                &mut expected,
                crate::StoryKey::MELNORME0_GRPOFFS0.start(),
                0x7856_3412,
            );
            assert_eq!(story.word(key), 0x7856_3412);
            assert_eq!(story.packed(), expected);
            assert_eq!(story.packed()[154] & 0xc0, bytes[154] & 0xc0);
        }
    }
    #[test]
    fn byte_and_word_keys_reject_ranges_outside_the_story() {
        assert_eq!(
            NUM_GAME_STATE_BITS,
            crate::StoryKey::SAMATRA_GRPOFFS3.end() + 1
        );
        assert!(std::panic::catch_unwind(|| StoryKey::new(8, 7)).is_err());
        assert!(std::panic::catch_unwind(|| StoryKey::new(0, 8)).is_err());
        assert!(std::panic::catch_unwind(|| StoryKey::new(
            NUM_GAME_STATE_BITS,
            NUM_GAME_STATE_BITS
        ))
        .is_err());
        assert!(std::panic::catch_unwind(|| StoryWordKey::new(usize::MAX)).is_err());
    }
}
