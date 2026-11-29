//! Math library — replaces C `libs/math/` (random.c, random2.c, sqrt.c).
//!
//! Park-Miller minimal standard RNG (CACM 1988) + integer square root.
//! Every stream is an owned `RandomContext`; the gameplay stream belongs to
//! the game's `World`, and planet generation keeps its own per-system stream.

pub mod battle_types;
pub mod velocity;

/// Native fixed-point SINE: normalize to the 64-entry table, multiply in i64,
/// then retain the original signed SIZE truncation.
#[inline]
pub fn sine(angle: i32, magnitude: i32) -> i16 {
    ((i64::from(SINE_TABLE[(angle & 63) as usize]) * i64::from(magnitude)) >> 14) as i16
}

#[inline]
pub fn cosine(angle: i32, magnitude: i32) -> i16 {
    sine(angle + 16, magnitude)
}

/// Signed shortest displacement after assignment to the native i16 coordinate.
#[inline]
pub const fn wrap_delta(delta: i16, extent: i32) -> i16 {
    if (delta as i32).abs() <= extent >> 1 {
        delta
    } else if delta < 0 {
        (extent + delta as i32) as i16
    } else {
        (delta as i32 - extent) as i16
    }
}

/// C `ANGLE_TO_FACING`, before the caller applies facing normalization.
#[inline]
pub const fn angle_to_facing(angle: i32) -> i32 {
    (angle + (1 << (CIRCLE_SHIFT - FACING_SHIFT - 1))) >> (CIRCLE_SHIFT - FACING_SHIFT)
}

/// C `FACING_TO_ANGLE`.
#[inline]
pub const fn facing_to_angle(facing: i32) -> i32 {
    facing << (CIRCLE_SHIFT - FACING_SHIFT)
}

/// C `NORMALIZE_ANGLE`.
#[inline]
pub const fn normalize_angle(angle: i32) -> i32 {
    angle & (FULL_CIRCLE as i32 - 1)
}

/// C `NORMALIZE_FACING`.
#[inline]
pub const fn normalize_facing(facing: i32) -> u16 {
    (facing & ((1 << FACING_SHIFT) - 1)) as u16
}

// ---------------------------------------------------------------------------
// Constants (Park-Miller LCG)
// ---------------------------------------------------------------------------

const A: u32 = 16807; // multiplier
const M: u32 = 2_147_483_647; // 2^31 - 1
const Q: u32 = 127_773; // M / A
const R: u32 = 2836; // M % A

/// Stream position of a game before anything seeds it (C `static DWORD seed`).
pub const INITIAL_SEED: u32 = 12345;

fn park_miller(seed: u32) -> u32 {
    let mut s = A
        .wrapping_mul(seed % Q)
        .wrapping_sub(R.wrapping_mul(seed / Q));
    if s > M {
        s -= M;
    } else if s == 0 {
        s = 1;
    }
    s
}

/// Coerce a requested seed into the generator's valid range.
///
/// Zero is not a usable Park-Miller seed and a value above the modulus is
/// reduced into range, matching the C generator.
fn coerce_seed(new_seed: u32) -> u32 {
    if new_seed == 0 {
        1
    } else if new_seed > M {
        new_seed - M
    } else {
        new_seed
    }
}

// ---------------------------------------------------------------------------
// RandomContext — heap-allocated independent RNG streams
// ---------------------------------------------------------------------------

/// Independent Park-Miller random stream.
#[repr(transparent)]
#[derive(Debug, Clone)]
pub struct RandomContext {
    seed: u32,
}

impl RandomContext {
    /// The current position in the stream (`RandomContext_GetSeed`). Reading
    /// it never advances the stream, so checksums and traces consume no draw.
    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// A context seeded the way `RandomContext_SeedRandom` would seed it.
    pub fn with_seed(seed: u32) -> Self {
        Self {
            seed: coerce_seed(seed),
        }
    }

    /// Advance the stream and return the next value (`RandomContext_Random`).
    pub fn next_random(&mut self) -> u32 {
        self.seed = park_miller(self.seed);
        self.seed
    }

    /// Reseed the stream (`RandomContext_SeedRandom`), returning the old seed.
    pub fn reseed(&mut self, new_seed: u32) -> u32 {
        std::mem::replace(&mut self.seed, coerce_seed(new_seed))
    }
}

// ---------------------------------------------------------------------------
// Integer square root — bit-manipulation algorithm from C sqrt.c
// ---------------------------------------------------------------------------

/// C: `COUNT square_root(DWORD value)` — returns u16
pub fn square_root(value: u32) -> u16 {
    let sig_word = (value >> 16) as u16;
    if sig_word > 0 {
        let mut mask: u16;
        let mut shift: u32;
        let mut v = value;

        // Find highest set bit in high word
        mask = 1 << 15;
        shift = 31;
        while mask & sig_word == 0 {
            mask >>= 1;
            shift -= 1;
        }
        shift >>= 1;
        mask = 1 << shift;

        let mut result: u16 = mask;
        let mut mask_squared: u32 = (mask as u32) << shift;
        let mut result_shift: u32 = mask_squared;
        v = v.wrapping_sub(mask_squared);

        while {
            mask >>= 1;
            mask != 0
        } {
            mask_squared >>= 1;
            mask_squared >>= 1;
            let remainder = result_shift + mask_squared;
            if remainder > v {
                result_shift >>= 1;
            } else {
                v -= remainder;
                result_shift = (result_shift >> 1) + mask_squared;
                result |= mask;
            }
        }
        result
    } else {
        let sig_word = value as u16;
        if sig_word > 0 {
            let mut mask: u16;
            let mut shift: u32;

            mask = 1 << 15;
            shift = 15;
            while mask & sig_word == 0 {
                mask >>= 1;
                shift -= 1;
            }
            shift >>= 1;
            mask = 1 << shift;

            let mut result: u16 = mask;
            let mut mask_squared: u16 = mask << shift;
            let mut result_shift: u16 = mask_squared;
            let mut sw = sig_word.wrapping_sub(mask_squared);

            while {
                mask >>= 1;
                mask != 0
            } {
                mask_squared >>= 1;
                mask_squared >>= 1;
                let remainder = result_shift.wrapping_add(mask_squared);
                if remainder > sw {
                    result_shift >>= 1;
                } else {
                    sw = sw.wrapping_sub(remainder);
                    result_shift = (result_shift >> 1) + mask_squared;
                    result |= mask;
                }
            }
            result
        } else {
            0
        }
    }
}

// ---------------------------------------------------------------------------
// Sine table + arctan — replaces C trans.c
// ---------------------------------------------------------------------------

/// C: `SIZE SINE_TABLE[]` — 64-entry sine lookup table.
/// Each entry is sin(angle) * 16384 (fixed-point, SIN_SHIFT=14).
/// UQM angle system: 0=North(-Y), 16=East(+X), 32=South(+Y), 48=West(-X).
/// Shared by the fixed-point trigonometry providers.
pub static SINE_TABLE: [i16; 64] = [
    -16384, -16305, -16069, -15679, -15137, -14449, -13623, -12665, -11585, -10394, -9102, -7723,
    -6270, -4756, -3197, -1608, 0, 1608, 3197, 4756, 6270, 7723, 9102, 10394, 11585, 12665, 13623,
    14449, 15137, 15679, 16069, 16305, 16384, 16305, 16069, 15679, 15137, 14449, 13623, 12665,
    11585, 10394, 9102, 7723, 6270, 4756, 3197, 1608, 0, -1608, -3197, -4756, -6270, -7723, -9102,
    -10394, -11585, -12665, -13623, -14449, -15137, -15679, -16069, -16305,
];

use battle_types::{CIRCLE_SHIFT, FACING_SHIFT, FULL_CIRCLE};

/// C: `COUNT arctan(SIZE delta_x, SIZE delta_y)` at SIZE width; the wide
/// battle arctangent is the one implementation.
pub fn arctan(delta_x: i16, delta_y: i16) -> u16 {
    battle_types::arctan(i32::from(delta_x), i32::from(delta_y))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_methods_preserve_coercion_draw_order_and_copy_position() {
        for seed in [0, 1, 12345, M, M + 1, u32::MAX] {
            let mut context = RandomContext::with_seed(seed);
            let mut expected = coerce_seed(seed);
            assert_eq!(context.seed(), expected);
            for _ in 0..100 {
                expected = park_miller(expected);
                assert_eq!(context.next_random(), expected);
            }
            let mut copy = context.clone();
            assert_eq!(context.next_random(), copy.next_random());
            let previous = context.seed();
            assert_eq!(context.reseed(0), previous);
            assert_eq!(context.seed(), 1);
        }
    }

    #[test]
    fn test_park_miller_range_and_determinism() {
        let mut seed = 12345u32;
        for _ in 0..1000 {
            seed = park_miller(seed);
            assert!((1..=M).contains(&seed), "seed {seed} out of range [1, M]");
        }
        // Determinism: same seed → same next value
        let s1 = park_miller(12345);
        let s2 = park_miller(12345);
        assert_eq!(s1, s2);
    }

    #[test]
    fn test_park_miller_known_value() {
        // First value from seed=12345: A*(12345%Q) - R*(12345/Q)
        // = 16807*12345 - 2836*0 = 207482415
        assert_eq!(park_miller(12345), 207482415);
    }

    #[test]
    fn seed_in_range_is_used_unchanged() {
        assert_eq!(coerce_seed(42), 42);
        assert_eq!(coerce_seed(M), M);
    }

    #[test]
    fn zero_seed_is_coerced_to_one() {
        assert_eq!(coerce_seed(0), 1);
    }

    #[test]
    fn seed_above_the_modulus_wraps_into_range() {
        assert_eq!(coerce_seed(M + 100), 100);
        assert_eq!(coerce_seed(M + 1), 1);
    }

    #[test]
    fn test_square_root_perfect_squares() {
        assert_eq!(square_root(0), 0);
        assert_eq!(square_root(1), 1);
        assert_eq!(square_root(4), 2);
        assert_eq!(square_root(9), 3);
        assert_eq!(square_root(16), 4);
        assert_eq!(square_root(25), 5);
        assert_eq!(square_root(100), 10);
        assert_eq!(square_root(10000), 100);
        assert_eq!(square_root(65535), 255); // max u16^2 - 1
    }

    #[test]
    fn test_square_root_large_values() {
        assert_eq!(square_root(1_000_000), 1000);
        assert_eq!(square_root(4_000_000), 2000);
        assert_eq!(square_root(0xFFFF_FFFF), 65535);
    }

    #[test]
    fn test_square_root_non_perfect() {
        // floor(sqrt(2)) = 1
        assert_eq!(square_root(2), 1);
        // floor(sqrt(3)) = 1
        assert_eq!(square_root(3), 1);
        // floor(sqrt(5)) = 2
        assert_eq!(square_root(5), 2);
        // floor(sqrt(8)) = 2
        assert_eq!(square_root(8), 2);
        // floor(sqrt(10)) = 3
        assert_eq!(square_root(10), 3);
    }

    /// Two games advanced in an interleaved order reproduce the values each
    /// game draws when it runs alone, so no draw crosses between owners.
    #[test]
    fn interleaved_games_keep_their_individual_streams() {
        let solo = |seed: u32, draws: usize| -> Vec<u32> {
            let mut game = crate::World::new();
            game.random.reseed(seed);
            (0..draws).map(|_| game.random.next_random()).collect()
        };
        let (mut first, mut second) = (crate::World::new(), crate::World::new());
        first.random.reseed(1);
        second.random.reseed(1437213463);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for round in 0..40 {
            a.push(first.random.next_random());
            if round % 3 == 0 {
                // A checksum or trace read between draws must not advance either game.
                let _ = (first.random.seed(), second.random.seed());
            }
            b.push(second.random.next_random());
            b.push(second.random.next_random());
        }
        assert_eq!(a, solo(1, 40));
        assert_eq!(b, solo(1437213463, 80));
        assert_eq!(a[..3], [16_807, 282_475_249, 1_622_650_073]);
    }

    #[test]
    fn a_new_game_starts_at_the_original_unseeded_position() {
        assert_eq!(crate::World::new().random.seed(), INITIAL_SEED);
        assert_eq!(crate::World::new().last_pkunk_sound, 0);
    }

    /// The bit-serial root against `u32::isqrt`, densely around every perfect
    /// square of both the 16-bit and the high-word branch.
    #[test]
    fn square_root_matches_the_library_root_around_perfect_squares() {
        for root in 0..=u32::from(u16::MAX) {
            let square = root * root;
            for value in [square.saturating_sub(1), square, square.saturating_add(1)] {
                assert_eq!(u32::from(square_root(value)), value.isqrt(), "{value}");
            }
        }
        for value in [u32::from(u16::MAX), 1 << 16, u32::MAX - 1, u32::MAX] {
            assert_eq!(u32::from(square_root(value)), value.isqrt(), "{value}");
        }
    }

    /// Ties at exactly half an extent keep their sign; one past flips it.
    #[test]
    fn wrap_delta_ties_and_axis_wrap_at_both_parities() {
        for extent in [8192, 8191, 2560] {
            let half = (extent >> 1) as i16;
            assert_eq!(wrap_delta(half, extent), half);
            assert_eq!(wrap_delta(-half, extent), -half);
            assert_eq!(
                wrap_delta(half + 1, extent),
                (i32::from(half) + 1 - extent) as i16
            );
            assert_eq!(
                wrap_delta(-half - 1, extent),
                (extent - i32::from(half) - 1) as i16
            );
            assert_eq!(wrap_delta(0, extent), 0);
        }
    }

    /// The `i32` facing helpers and the `u16` battle helpers are one domain.
    #[test]
    fn facing_helpers_agree_at_both_widths() {
        use battle_types as narrow;
        for angle in 0..=u16::MAX {
            let wide = i32::from(angle);
            assert_eq!(normalize_angle(wide) as u16, narrow::normalize_angle(angle));
            if angle < u16::MAX - 2 {
                assert_eq!(angle_to_facing(wide) as u16, narrow::angle_to_facing(angle));
            }
            if angle < 1 << 14 {
                assert_eq!(facing_to_angle(wide) as u16, narrow::facing_to_angle(angle));
            }
            assert_eq!(normalize_facing(wide), narrow::normalize_facing(angle));
        }
        assert_eq!(normalize_facing(-1), 15);
        assert_eq!(normalize_angle(-1), 63);
    }

    /// The `i16` and `i32` fixed-point sine/cosine agree wherever the product
    /// fits a SIZE, and both use the C orientation and arithmetic shift.
    #[test]
    fn trigonometry_agrees_at_both_widths() {
        for angle in 0..256 {
            for magnitude in [-32767, -1600, -1, 0, 1, 7, 100, 1600, 32767] {
                let wide = battle_types::sine(angle as u16, magnitude);
                assert_eq!(
                    i32::from(sine(angle, magnitude)),
                    wide,
                    "{angle} {magnitude}"
                );
                assert_eq!(
                    i32::from(cosine(angle, magnitude)),
                    battle_types::cosine(angle as u16, magnitude)
                );
            }
        }
        assert_eq!(sine(1, 8), -8);
        assert_eq!(sine(33, 8), 7);
    }

    #[test]
    fn arctan_keeps_the_c_quadrants_and_zero_vector() {
        assert_eq!(arctan(0, 0), 64);
        assert_eq!(arctan(0, -10), 0);
        assert_eq!(arctan(10, 0), 16);
        assert_eq!(arctan(0, 10), 32);
        assert_eq!(arctan(-10, 0), 48);
        assert_eq!(arctan(i16::MIN, i16::MIN), arctan(-1, -1));
        assert_eq!(arctan(i16::MAX, 1), 16);
    }
}
