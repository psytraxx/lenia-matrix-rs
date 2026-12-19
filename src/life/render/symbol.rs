//! Symbol: inside a mask from [`super::super::symbols`] the brightness
//! flips, so the symbol glows where the world is dark and the creatures cut
//! dark holes through it. The glow is one saturated colour, opposite the
//! scene's hue on the colour wheel (so it follows the drift and the beat
//! jumps, and always stands out from the creatures), up to `FILL` bright.
//! It breathes by `BREATH` over `BREATH_MS` on its own, and each beat lifts
//! it by up to `BEAT_FILL` while it echoes. Runs last, on the whole panel
//! (the symbols are not mirror-symmetric like the world), so the anaglyph
//! flips too.

use super::super::symbols::{Mask, SYMBOLS};
use super::super::util::sin;
use super::colour::{HUE, hsv};
use super::{Px, TAU};

const FILL: f32 = 0.85;
const BREATH: f32 = 0.15;
const BREATH_MS: u64 = 4000;
const BEAT_FILL: f32 = 0.25;

/// One frame's symbol.
pub(super) struct Symbol {
    mask: &'static Mask,
    /// Strength of 256.
    strength: u32,
    /// The glow at full brightness, and how bright it is, of 256.
    colour: Px,
    fill: u32,
}

impl Symbol {
    /// Symbol `index` at `strength` (0..=1), with the beat's `echo`, over a
    /// scene whose base hue is `hue`.
    pub(super) fn new(index: usize, strength: f32, echo: f32, now_ms: u64, hue: i32) -> Self {
        let breath = 1.0 + BREATH * sin(TAU * (now_ms % BREATH_MS) as f32 / BREATH_MS as f32);
        Self {
            mask: &SYMBOLS[index % SYMBOLS.len()].1,
            strength: (strength * 256.0) as u32,
            colour: hsv(hue + HUE / 2, 255, 255),
            fill: ((FILL * breath + BEAT_FILL * echo).min(1.0) * 256.0) as u32,
        }
    }

    /// Mask level at panel pixel (`x`, `y`), 0..=255.
    #[inline(always)]
    fn level(&self, x: usize, y: usize) -> u32 {
        match self.mask[y].as_bytes()[x] {
            d @ b'1'..=b'9' => (d - b'0') as u32 * 17,
            d @ b'a'..=b'f' => (d - b'a' + 10) as u32 * 17,
            _ => 0,
        }
    }

    /// `px` at panel pixel (`x`, `y`) with the symbol over it.
    #[inline(always)]
    pub(super) fn apply(&self, x: usize, y: usize, px: Px) -> Px {
        if self.strength == 0 {
            return px;
        }
        let a = (self.level(x, y) * self.strength) >> 8;
        if a == 0 {
            return px;
        }
        let dark = ((255 - px.r.max(px.g).max(px.b) as u32) * self.fill) >> 8;
        let ch = |c: u8, t: u8| ((c as u32 * (255 - a) + t as u32 * dark / 255 * a) / 255) as u8;
        Px {
            r: ch(px.r, self.colour.r),
            g: ch(px.g, self.colour.g),
            b: ch(px.b, self.colour.b),
        }
    }
}
