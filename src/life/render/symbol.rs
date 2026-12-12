//! Symbol: inside a mask from [`super::super::symbols`] the brightness
//! flips, so the symbol glows where the world is dark and the creatures cut
//! dark holes through it. The glow takes the scene's colour, never plain
//! white: the colour of the creatures nearby (block means over `BLOCK`
//! cells, blended between blocks), the whole frame's where none are near,
//! lifted toward white by `WHITE`, up to `FILL` bright. It breathes by
//! `BREATH` over `BREATH_MS` on its own, and each beat lifts it by up to
//! `BEAT_FILL` while it echoes. Runs last, on the whole panel (the symbols
//! are not mirror-symmetric like the world), so the anaglyph flips too.

use super::super::symbols::{Mask, SYMBOLS};
use super::super::util::sin;
use super::{Px, N, Q, TAU};

const BLOCK: usize = 4;
const BLOCKS: usize = Q / BLOCK;
/// A block mean at least this bright (of 255) is all local colour, darker
/// blends toward the frame's.
const LOCAL_FULL: u32 = 64;
const WHITE: u32 = 90;
const FILL: f32 = 0.6;
const BREATH: f32 = 0.15;
const BREATH_MS: u64 = 4000;
const BEAT_FILL: f32 = 0.25;

/// One frame's symbol.
pub(super) struct Symbol {
    mask: &'static Mask,
    /// Strength of 256.
    strength: u32,
    /// Fill brightness of 256.
    fill: u32,
    /// Mean colour of each block of the quadrant, and of all of it, each
    /// scaled to its brightest channel 255.
    blocks: [(u32, u32, u32, u32); BLOCKS * BLOCKS],
    frame: (u32, u32, u32),
}

/// `c` scaled so its brightest channel is 255 (white when black).
fn full(c: (u32, u32, u32)) -> (u32, u32, u32) {
    let m = c.0.max(c.1).max(c.2).max(1);
    if c == (0, 0, 0) { (255, 255, 255) } else { (c.0 * 255 / m, c.1 * 255 / m, c.2 * 255 / m) }
}

impl Symbol {
    /// Symbol `index` at `strength` (0..=1) over the finished quadrant
    /// `src`, with the beat's `echo`.
    pub(super) fn new(index: usize, strength: f32, echo: f32, now_ms: u64, src: &[Px; Q * Q]) -> Self {
        let breath = 1.0 + BREATH * sin(TAU * (now_ms % BREATH_MS) as f32 / BREATH_MS as f32);
        let fill = ((FILL * breath + BEAT_FILL * echo).min(1.0) * 256.0) as u32;
        let mut s = Self {
            mask: &SYMBOLS[index % SYMBOLS.len()].1,
            strength: (strength * 256.0) as u32,
            fill,
            blocks: [(0, 0, 0, 0); BLOCKS * BLOCKS],
            frame: (0, 0, 0),
        };
        if s.strength == 0 {
            return s;
        }
        let mut total = (0, 0, 0);
        for (b, block) in s.blocks.iter_mut().enumerate() {
            let (bx, by) = ((b % BLOCKS) * BLOCK, (b / BLOCKS) * BLOCK);
            let mut sum = (0, 0, 0);
            for y in by..by + BLOCK {
                for px in &src[y * Q + bx..y * Q + bx + BLOCK] {
                    sum = (sum.0 + px.r as u32, sum.1 + px.g as u32, sum.2 + px.b as u32);
                }
            }
            total = (total.0 + sum.0, total.1 + sum.1, total.2 + sum.2);
            let n = (BLOCK * BLOCK) as u32;
            let mean = (sum.0 / n, sum.1 / n, sum.2 / n);
            let (r, g, b) = full(mean);
            *block = (r, g, b, (mean.0.max(mean.1).max(mean.2) * 255 / LOCAL_FULL).min(255));
        }
        s.frame = full(total);
        s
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

    /// The glow's colour at quadrant cell (`x`, `y`): the blocks around it
    /// blended, toward the frame's colour where they are dark, toward white
    /// by `WHITE`.
    #[inline(always)]
    fn tint(&self, x: usize, y: usize) -> (u32, u32, u32) {
        // Block centres sit at BLOCK/2 - 1/2; positions in 1/BLOCK blocks.
        let at = |v: usize| (v * 2 + 1).saturating_sub(BLOCK) * 128 / BLOCK;
        let (fx, fy) = (at(x), at(y));
        let (x0, y0) = ((fx >> 8).min(BLOCKS - 1), (fy >> 8).min(BLOCKS - 1));
        let (x1, y1) = ((x0 + 1).min(BLOCKS - 1), (y0 + 1).min(BLOCKS - 1));
        let (tx, ty) = ((fx & 255) as u32, (fy & 255) as u32);
        let b = |bx: usize, by: usize| self.blocks[by * BLOCKS + bx];
        let (p00, p10, p01, p11) = (b(x0, y0), b(x1, y0), b(x0, y1), b(x1, y1));
        let ch = |get: fn(&(u32, u32, u32, u32)) -> u32| {
            let top = get(&p00) * (256 - tx) + get(&p10) * tx;
            let bottom = get(&p01) * (256 - tx) + get(&p11) * tx;
            (top * (256 - ty) + bottom * ty) >> 16
        };
        let w = ch(|p| p.3);
        let mix = |local: u32, frame: u32| {
            let c = (local * w + frame * (255 - w)) / 255;
            WHITE + c * (255 - WHITE) / 255
        };
        (mix(ch(|p| p.0), self.frame.0), mix(ch(|p| p.1), self.frame.1), mix(ch(|p| p.2), self.frame.2))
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
        let (qx, qy) = (if x < Q { x } else { N - 1 - x }, if y < Q { y } else { N - 1 - y });
        let tint = self.tint(qx, qy);
        let dark = ((255 - px.r.max(px.g).max(px.b) as u32) * self.fill) >> 8;
        let ch = |c: u8, t: u32| ((c as u32 * (255 - a) + t * dark / 255 * a) / 255) as u8;
        Px { r: ch(px.r, tint.0), g: ch(px.g, tint.1), b: ch(px.b, tint.2) }
    }
}
