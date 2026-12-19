//! The base colour: full-saturation hue from time, density, distance from
//! the centre and growth.

use super::Px;

/// One full trip around the colour wheel.
pub(super) const HUE_PERIOD_MS: u64 = 12_000;
/// Hue units: 6 sectors of 256.
pub(super) const HUE: i32 = 6 * 256;
/// Hue gained per density level (0..=255): contour bands across a creature.
pub(super) const HUE_PER_DENSITY: i32 = 3;
/// Hue gained per cell of distance from the centre: concentric rings.
pub(super) const HUE_PER_CELL: i32 = 28;
/// Hue swing from growth (-127..=127): growing fronts vs decaying tails.
pub(super) const HUE_PER_GROWTH: i32 = 2;
/// Hue offset between species (by `Species::hue`).
pub(super) const HUE_PER_SPECIES: i32 = 300;

/// Full-saturation-ish HSV to RGB: `h` in 0..HUE, `s` and `v` in 0..=255.
#[inline(always)]
pub(super) fn hsv(h: i32, s: u32, v: u32) -> Px {
    let h = h.rem_euclid(HUE) as u32;
    let (sector, f) = (h >> 8, h & 255);
    let p = v * (255 - s) / 255;
    let q = v * (255 - s * f / 255) / 255;
    let t = v * (255 - s * (255 - f) / 255) / 255;
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Px {
        r: r as u8,
        g: g as u8,
        b: b as u8,
    }
}
