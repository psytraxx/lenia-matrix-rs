//! Anaglyph: the red channel comes from the picture shifted one way, green
//! and blue from it shifted the other way (red/cyan double vision, overlaps
//! keep their colour). The split swings slowly through zero and back, up to
//! `SPLIT` cells each way once per `SPLIT_MS`, so red and cyan trade sides
//! and the picture seems to float forward and back, with or without music.
//! Bass widens the swing up to `1 + BASS_SPLIT` times, and each beat pulls
//! it up to `BEAT_SPLIT` cells further while it echoes. Runs after the
//! palette, so the split stays red/cyan whatever the colours.

use super::super::util::sin;
use super::grid::{fixed, sample};
use super::{Px, Q, TAU};

const SPLIT: f32 = 1.5;
const SPLIT_MS: u64 = 7000;
const BASS_SPLIT: f32 = 1.0;
const BEAT_SPLIT: f32 = 1.5;

/// Splits the quadrant `src` at `strength` (0..=1), with the smoothed
/// `bass` and the beat's `echo`, handing `put` each cell's colour for the
/// left half and for the right. The right half is the left mirrored, so it
/// takes red and cyan the other way round and the whole picture splits the
/// same way.
#[inline(always)]
pub(super) fn pass(
    strength: f32,
    bass: f32,
    echo: f32,
    now_ms: u64,
    src: &[Px; Q * Q],
    mut put: impl FnMut(usize, usize, Px, Px),
) {
    let swing = sin(TAU * (now_ms % SPLIT_MS) as f32 / SPLIT_MS as f32);
    let split =
        strength * (SPLIT * (1.0 + BASS_SPLIT * bass) * swing + BEAT_SPLIT * echo * swing.signum());
    let shift = (split * 256.0) as i32;
    for y in 0..Q {
        for x in 0..Q {
            let (left, right) = if shift != 0 {
                let (sx, sy) = (fixed(x as f32, 256.0), fixed(y as f32, 256.0));
                let a = sample(src, sx + shift, sy);
                let b = sample(src, sx - shift, sy);
                let px = |red: (u32, u32, u32), cyan: (u32, u32, u32)| Px {
                    r: red.0 as u8,
                    g: cyan.1 as u8,
                    b: cyan.2 as u8,
                };
                (px(a, b), px(b, a))
            } else {
                let px = src[y * Q + x];
                (px, px)
            };
            put(x, y, left, right);
        }
    }
}
