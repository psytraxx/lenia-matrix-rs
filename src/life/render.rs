//! Turns snapshots into colours: full-saturation hue from time, density,
//! distance from the centre and growth, blended between the last two steps
//! and mirrored into the four quadrants.

use super::canvas::{Canvas, Output};
use super::util::sqrt;
use super::{N, Q};

/// One full trip around the colour wheel.
const HUE_PERIOD_MS: u64 = 12_000;
/// Hue units: 6 sectors of 256.
const HUE: i32 = 6 * 256;
/// Hue gained per density level (0..=255): contour bands across a creature.
const HUE_PER_DENSITY: i32 = 3;
/// Hue gained per cell of distance from the centre: concentric rings.
const HUE_PER_CELL: i32 = 28;
/// Hue swing from growth (-127..=127): growing fronts vs decaying tails.
const HUE_PER_GROWTH: i32 = 2;
/// Hue offset between species (by `Species::hue`), crossfaded on blends.
const HUE_PER_SPECIES: i32 = 300;

/// Full-saturation-ish HSV to RGB: `h` in 0..HUE, `s` and `v` in 0..=255.
fn hsv(h: i32, s: u32, v: u32) -> Px {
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
    Px { r: r as u8, g: g as u8, b: b as u8 }
}

/// An 8-bit "intended look" colour (before gamma and bit depth).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Px {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// What the renderer needs from one simulation step.
pub struct Snapshot {
    /// Density A in 0..=65535 over the top-left quadrant.
    pub a: [u16; Q * Q],
    /// Growth G in -127..=127 over the top-left quadrant.
    pub g: [i8; Q * Q],
    /// Fade, 0..=255.
    pub level: u8,
    pub hue: u8,
    /// Crossfade from `hue_from` (0) to `hue` (255).
    pub hue_from: u8,
    pub blend: u8,
}

impl Snapshot {
    pub const EMPTY: Snapshot =
        Snapshot { a: [0; Q * Q], g: [0; Q * Q], level: 0, hue: 0, hue_from: 0, blend: 255 };
}

/// Gamma for the panel.
pub const GAMMA: f32 = 2.0;

pub struct Renderer {
    out: Output,
    /// Distance of each quadrant cell from the panel centre, in cells.
    radius: [u8; Q * Q],
}

impl Renderer {
    pub fn new(planes: u32) -> Self {
        let mut radius = [0u8; Q * Q];
        for (i, r) in radius.iter_mut().enumerate() {
            let c = (N as f32 - 1.0) / 2.0;
            let (dx, dy) = ((i % Q) as f32 - c, (i / Q) as f32 - c);
            *r = sqrt(dx * dx + dy * dy) as u8;
        }
        Self { out: Output::new(GAMMA, planes), radius }
    }

    /// Draws `prev` blended toward `cur` by `t` (0..=256); `now_ms` drives
    /// the colour drift. In IRAM on the device, like the simulation's hot
    /// loops.
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.render"))]
    #[inline(never)]
    pub fn render<C: Canvas>(
        &mut self,
        prev: &Snapshot,
        cur: &Snapshot,
        t: u32,
        now_ms: u64,
        canvas: &mut C,
    ) {
        let t = t.min(256) as i32;
        // Species crossfade (0..=256 toward the current species).
        let b255 = prev.blend as i32 + (cur.blend as i32 - prev.blend as i32) * t / 256;
        let blend = b255 * 256 / 255;
        // Hue base: drifting with time, offset per species.
        let h_from = cur.hue_from as i32 * HUE_PER_SPECIES;
        let h_to = cur.hue as i32 * HUE_PER_SPECIES;
        let hue0 = ((now_ms % HUE_PERIOD_MS) * HUE as u64 / HUE_PERIOD_MS) as i32
            + h_from
            + (h_to - h_from) * blend / 256;
        let level = (prev.level as i32 + (cur.level as i32 - prev.level as i32) * t / 256) as u32;
        self.out.next_frame();
        for y in 0..Q {
            for x in 0..Q {
                let i = y * Q + x;
                let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
                let a = (a0 + (a1 - a0) * t / 256) as u32;
                let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
                let g = g0 + (g1 - g0) * t / 256;
                let d = a >> 8;
                let h = hue0 + d as i32 * HUE_PER_DENSITY + self.radius[i] as i32 * HUE_PER_CELL + g * HUE_PER_GROWTH;
                // Bright quickly, white-hot cores.
                let v = ((d * 3 / 2).min(255) * level) >> 8;
                let s = 255 - d.saturating_sub(200) * 2;
                let px = hsv(h, s, v);
                // One colour, four mirrored pixels (each dithered at its own
                // position).
                let (mx, my) = (N - 1 - x, N - 1 - y);
                for (px_x, px_y) in [(x, y), (mx, y), (x, my), (mx, my)] {
                    canvas.set(px_x as i32, px_y as i32, self.out.map(px_x, px_y, px));
                }
            }
        }
    }
}
