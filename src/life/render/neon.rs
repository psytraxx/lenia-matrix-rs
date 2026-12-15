//! Neon: only the creatures' outlines glow, where the brightness changes
//! (a Sobel filter), in rainbow rings `RING` cells wide that run inward
//! once per `RING_MS`. Dimmed to `REST` between beats (without audio too),
//! full on the beat.

use super::colour::{HUE, hsv};
use super::grid::{RSTEPS, fold};
use super::{Px, Q, lerp, value};

const RING: i32 = 45;
const RING_MS: u64 = 2000;
const REST: f32 = 0.75;
/// Edges fainter than this (of 255) stay dark.
const FLOOR: u32 = 30;

/// Outlines `buf` at `strength` (0..=1), given each cell's distance from
/// the centre and the beat's `echo`.
#[inline(never)]
pub(super) fn pass(
    strength: f32,
    echo: f32,
    now_ms: u64,
    radius: &[u8; Q * Q],
    buf: &mut [Px; Q * Q],
) {
    let s = (strength * 256.0) as u32;
    if s == 0 {
        return;
    }
    let mut v = [0u8; Q * Q];
    for (v, px) in v.iter_mut().zip(buf.iter()) {
        *v = value(*px) as u8;
    }
    let gain = ((REST + (1.0 - REST) * echo) * 256.0) as u32;
    let spin = ((now_ms % RING_MS) * HUE as u64 / RING_MS) as i32;
    for y in 0..Q {
        let (up, row, down) = (fold(y as i32 - 1) * Q, y * Q, fold(y as i32 + 1) * Q);
        for x in 0..Q {
            let (l, r) = (fold(x as i32 - 1), fold(x as i32 + 1));
            let at = |i: usize| v[i] as i32;
            let gx = at(up + r) + 2 * at(row + r) + at(down + r)
                - at(up + l)
                - 2 * at(row + l)
                - at(down + l);
            let gy = at(down + l) + 2 * at(down + x) + at(down + r)
                - at(up + l)
                - 2 * at(up + x)
                - at(up + r);
            let edge = ((gx.unsigned_abs() + gy.unsigned_abs()) / 3)
                .saturating_sub(FLOOR)
                .min(255);
            let hue = radius[row + x] as i32 * HUE / (RING * RSTEPS as i32) + spin;
            buf[row + x] = lerp(buf[row + x], hsv(hue, 245, (edge * gain) >> 8), s);
        }
    }
}
