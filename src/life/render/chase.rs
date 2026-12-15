//! Chase: an LED wall running to the beat. Square rings `TILE` cells wide
//! light up one after the other from the centre outward, two per beat:
//! inside, the brightness flips and the creatures are holes in a glow
//! opposite the scene's hue, flaring on the step. The rest is dimmed to
//! `DIM` but for a few tiles (`LIT`), others each beat.

use super::colour::{HUE, hsv};
use super::{Px, Q, lerp, value};

const TILE: usize = 8;
const RINGS: usize = Q / TILE;
const HUE_PER_RING: i32 = HUE / 12;
const DIM: u32 = 90;
const LIT: u32 = 230;
/// Glow of 256 at rest and how much more on the step.
const GLOW: u32 = 80;
const FLARE: u32 = 130;
/// A ring's step fades over this.
const STEP_MS: u64 = 230;

/// Runs the chase over `buf` at `strength` (0..=1), `age` ms after beat
/// number `beat`, over a scene whose base hue is `hue`.
#[inline(never)]
pub(super) fn pass(strength: f32, beat: u32, age: u64, hue: i32, buf: &mut [Px; Q * Q]) {
    let s = (strength * 256.0) as u32;
    if s == 0 {
        return;
    }
    let (half, age) = if age < STEP_MS {
        (0, age)
    } else {
        (1, age - STEP_MS)
    };
    let on = (beat as usize * 2 + half) % RINGS;
    let glow = GLOW + FLARE * (STEP_MS - age.min(STEP_MS)) as u32 / STEP_MS as u32;
    let colour = hsv(hue + HUE / 2 + on as i32 * HUE_PER_RING, 230, 255);
    for (i, p) in buf.iter_mut().enumerate() {
        let (tx, ty) = (i % Q / TILE, i / Q / TILE);
        let scale = |p: Px, k: u32| {
            let ch = |c: u8| ((c as u32 * k) >> 8) as u8;
            Px {
                r: ch(p.r),
                g: ch(p.g),
                b: ch(p.b),
            }
        };
        let to = if RINGS - 1 - tx.min(ty) == on {
            scale(colour, ((255 - value(*p)) * glow) >> 8)
        } else if (tx * 5 + ty * 11 + beat as usize * 3).is_multiple_of(4) {
            scale(*p, LIT)
        } else {
            scale(*p, DIM)
        };
        *p = lerp(*p, to, s);
    }
}
