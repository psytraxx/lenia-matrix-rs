//! Swish: copies of the picture turned about the centre (`SWISH_TAPS`
//! turns, up to the streak's length), each fainter the further it is
//! turned, stay wherever they are brighter: light streaks along circles.
//! The streak swings like a pendulum, trailing one way and then the other,
//! up to `SWISH` radians long once per `SWISH_MS`, with or without music.
//! Bass lengthens it up to `1 + BASS_SWISH` times, and each beat whooshes
//! it up to `BEAT_SWISH` radians further while it echoes.

use super::super::util::{cos, sin};
use super::grid::{CENTRE, fixed, nearest};
use super::{Px, Q, TAU};

const SWISH: f32 = 0.16;
const SWISH_MS: u64 = 5000;
const BASS_SWISH: f32 = 1.0;
const BEAT_SWISH: f32 = 0.3;
const SWISH_TAPS: usize = 3;

/// Swishes the quadrant `src` at `strength` (0..=1), with the smoothed
/// `bass` and the beat's `echo`, handing each cell to `put`.
#[inline(always)]
pub(super) fn pass(
    strength: f32,
    bass: f32,
    echo: f32,
    now_ms: u64,
    src: &[Px; Q * Q],
    mut put: impl FnMut(usize, Px),
) {
    let swing = sin(TAU * (now_ms % SWISH_MS) as f32 / SWISH_MS as f32);
    let swish =
        strength * (SWISH * (1.0 + BASS_SWISH * bass) * swing + BEAT_SWISH * echo * swing.signum());
    if swish == 0.0 {
        for (i, &px) in src.iter().enumerate() {
            put(i, px);
        }
        return;
    }
    // Each turn, all to the side the streak trails, as (cos, sin, weight
    // of 256).
    let mut turns = [(1.0f32, 0.0f32, 0u32); SWISH_TAPS];
    for (k, turn) in turns.iter_mut().enumerate() {
        let tap = k + 1;
        let a = swish * tap as f32 / SWISH_TAPS as f32;
        *turn = (
            cos(a),
            sin(a),
            (256 * (SWISH_TAPS + 1 - tap) / (SWISH_TAPS + 1)) as u32,
        );
    }
    let c = CENTRE;
    for y in 0..Q {
        let row = y * Q;
        // Turned coordinates are linear along a row: start and step per
        // turn, in 1/65536 cells so 32 steps don't drift.
        let dy = y as f32 - c;
        let mut at = [(0i32, 0i32, 0i32, 0i32); SWISH_TAPS];
        for (a, &(cs, sn, _)) in at.iter_mut().zip(&turns) {
            let (u, v) = (c - c * cs - dy * sn, c - c * sn + dy * cs);
            *a = (
                fixed(u, 65536.0),
                fixed(v, 65536.0),
                (cs * 65536.0) as i32,
                (sn * 65536.0) as i32,
            );
        }
        for x in 0..Q {
            let mut p = src[row + x];
            // The faded taps take the nearest cell: blending doesn't show.
            for (a, &(_, _, w)) in at.iter_mut().zip(&turns) {
                let q = nearest(src, a.0 >> 8, a.1 >> 8);
                (a.0, a.1) = (a.0 + a.2, a.1 + a.3);
                let f = |v: u8| ((v as u32 * w) >> 8) as u8;
                p = Px {
                    r: p.r.max(f(q.r)),
                    g: p.g.max(f(q.g)),
                    b: p.b.max(f(q.b)),
                };
            }
            put(row + x, p);
        }
    }
}
