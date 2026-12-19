//! Sparkle: lit cells (density over `SPARKLE_MIN`) twinkle as small stars
//! (the cell, and its four neighbours at `1/SPARKLE_ARM`), each flaring and
//! fading over `TWINKLE_MS`; a cell starts one with a chance of
//! `SPARKLE_RATE` in 256 per twinkle, up to `SPARKLE_BEAT` more right after
//! a beat (easing back over `SPARKLE_BEAT_MS`). Stateless: whether a cell
//! twinkles is a hash of the cell and the twinkle. Drawn before the trails
//! are stored, so with trails they stream out like comets.

use super::super::util::hash;
use super::grid::fold;
use super::{Field, Px, Q};

const TWINKLE_MS: u32 = 600;
const SPARKLE_RATE: u32 = 10;
const SPARKLE_BEAT: u32 = 64;
const SPARKLE_BEAT_MS: u64 = 600;
const SPARKLE_MIN: i16 = 24;
const SPARKLE_ARM: u32 = 3;

/// One frame's sparkle.
pub(super) struct Sparkle {
    /// Strength of 256.
    strength: u32,
    /// Chance in 256 per twinkle.
    rate: u32,
    now_ms: u64,
}

impl Sparkle {
    /// At `strength` (0..=1), with the time since the last beat (`None`
    /// without audio).
    pub(super) fn new(strength: f32, now_ms: u64, beat_age: Option<u64>) -> Self {
        let rate = SPARKLE_RATE
            + match beat_age {
                Some(age) if age < SPARKLE_BEAT_MS => {
                    SPARKLE_BEAT * (SPARKLE_BEAT_MS - age) as u32 / SPARKLE_BEAT_MS as u32
                }
                _ => 0,
            };
        Self {
            strength: (256.0 * strength) as u32,
            rate,
            now_ms,
        }
    }

    /// Cell (`x`, `y`)'s twinkle on its own clock, brightness 0..=255.
    #[inline(always)]
    fn twinkle(&self, field: &Field, x: usize, y: usize) -> u32 {
        let i = y * Q + x;
        if field[i].0 <= SPARKLE_MIN {
            return 0;
        }
        let i = i as u32;
        let tt = (self.now_ms as u32).wrapping_add(hash(i) % TWINKLE_MS);
        if hash(i ^ (tt / TWINKLE_MS).wrapping_mul(0x9e37_79b9)) & 255 >= self.rate {
            return 0;
        }
        let b = 255 - ((tt % TWINKLE_MS) * 510 / TWINKLE_MS).abs_diff(255);
        (b * b) >> 8
    }

    /// `px` at quadrant cell (`x`, `y`) with any star over it.
    #[inline(always)]
    pub(super) fn apply(&self, field: &Field, x: usize, y: usize, px: Px) -> Px {
        if self.strength == 0 {
            return px;
        }
        let (l, r, u, dn) = (
            fold(x as i32 - 1),
            fold(x as i32 + 1),
            fold(y as i32 - 1),
            fold(y as i32 + 1),
        );
        let arms = self
            .twinkle(field, l, y)
            .max(self.twinkle(field, r, y))
            .max(self.twinkle(field, x, u))
            .max(self.twinkle(field, x, dn));
        let b = self.twinkle(field, x, y).max(arms / SPARKLE_ARM);
        let w = ((b * self.strength) >> 8) as u8;
        Px {
            r: px.r.max(w),
            g: px.g.max(w),
            b: px.b.max(w),
        }
    }
}
