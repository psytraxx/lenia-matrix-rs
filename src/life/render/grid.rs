//! The quadrant grid: folding panel coordinates into the top-left quadrant,
//! sampling a quadrant buffer anywhere on the panel, and distance tables.

use super::Px;
use super::{N, Q};
use super::super::util::sqrt;

/// The panel centre, in cells.
pub(super) const CENTRE: f32 = (N as f32 - 1.0) / 2.0;
/// Distance tables are in steps of 1/`RSTEPS` cell.
pub(super) const RSTEPS: f32 = 4.0;

/// Distance of each quadrant cell from (`c`, `c`), in 1/`RSTEPS` cells.
pub(super) fn radii(c: f32) -> [u8; Q * Q] {
    let mut radius = [0u8; Q * Q];
    for (i, r) in radius.iter_mut().enumerate() {
        let (dx, dy) = ((i % Q) as f32 - c, (i / Q) as f32 - c);
        *r = (sqrt(dx * dx + dy * dy) * RSTEPS + 0.5) as u8;
    }
    radius
}

/// Folds a panel coordinate (any integer) into the top-left quadrant: the
/// world wraps around (a torus) and mirrors at both centre lines.
#[inline(always)]
pub(super) fn fold(v: i32) -> usize {
    // N is a power of two: masking is the Euclidean remainder.
    let v = (v & (N as i32 - 1)) as usize;
    if v >= Q { N - 1 - v } else { v }
}

/// A panel coordinate in `sample`'s units, times `scale` (256 or 65536).
#[inline(always)]
pub(super) fn fixed(v: f32, scale: f32) -> i32 {
    ((v + N as f32) * scale) as i32
}

/// `buf` (a quadrant) at panel position (`sx`, `sy`) in 1/256 cells, offset
/// by `N` cells so truncation floors (see `fixed`), bilinear, mirrored and
/// wrapped like the world.
#[inline(always)]
pub(super) fn sample(buf: &[Px; Q * Q], sx: i32, sy: i32) -> (u32, u32, u32) {
    let (tx, ty) = ((sx & 255) as u32, (sy & 255) as u32);
    let (x0, y0) = ((sx >> 8) - N as i32, (sy >> 8) - N as i32);
    let (xa, xb, ya, yb) = (fold(x0), fold(x0 + 1), fold(y0) * Q, fold(y0 + 1) * Q);
    let (p00, p10, p01, p11) = (buf[xa + ya], buf[xb + ya], buf[xa + yb], buf[xb + yb]);
    let ch = |get: fn(&Px) -> u8| {
        let top = get(&p00) as u32 * (256 - tx) + get(&p10) as u32 * tx;
        let bottom = get(&p01) as u32 * (256 - tx) + get(&p11) as u32 * tx;
        (top * (256 - ty) + bottom * ty) >> 16
    };
    (ch(|p| p.r), ch(|p| p.g), ch(|p| p.b))
}

/// `buf` at (`sx`, `sy`) like `sample`, but the nearest cell: a quarter of
/// the work, where blending doesn't show.
#[inline(always)]
pub(super) fn nearest(buf: &[Px; Q * Q], sx: i32, sy: i32) -> Px {
    buf[fold(((sy + 128) >> 8) - N as i32) * Q + fold(((sx + 128) >> 8) - N as i32)]
}
