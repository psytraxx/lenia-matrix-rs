//! Turns snapshots into colours: full-saturation hue from time, density,
//! distance from the centre and growth, blended between the last two steps
//! and mirrored into the four quadrants. With live audio, loudness sets the
//! brightness, bass tightens the rings, and each beat jumps the hue and
//! flashes.

use super::audio::Audio;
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
/// Hue offset between species (by `Species::hue`).
const HUE_PER_SPECIES: i32 = 300;
/// Audio: brightness (of 256) at silence and full loudness; a beat flashes
/// to full and fades over `BEAT_MS`, and jumps the hue by `HUE_PER_BEAT`.
const QUIET_GAIN: u32 = 70;
const LOUD_GAIN: u32 = 200;
const BEAT_MS: u64 = 300;
const HUE_PER_BEAT: i32 = HUE / 8;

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
    /// Species hue offset step.
    pub hue: u8,
}

impl Snapshot {
    pub const EMPTY: Snapshot =
        Snapshot { a: [0; Q * Q], g: [0; Q * Q], hue: 0 };
}

/// Gamma for the panel.
pub const GAMMA: f32 = 2.0;

pub struct Renderer {
    out: Output,
    /// Distance of each quadrant cell from the panel centre, in cells.
    radius: [u8; Q * Q],
    /// Beats seen, when the last one came, and the hue jumps so far.
    beats: u32,
    beat_ms: u64,
    beat_hue: i32,
}

impl Renderer {
    pub fn new(planes: u32) -> Self {
        let mut radius = [0u8; Q * Q];
        for (i, r) in radius.iter_mut().enumerate() {
            let c = (N as f32 - 1.0) / 2.0;
            let (dx, dy) = ((i % Q) as f32 - c, (i / Q) as f32 - c);
            *r = sqrt(dx * dx + dy * dy) as u8;
        }
        Self { out: Output::new(GAMMA, planes), radius, beats: 0, beat_ms: 0, beat_hue: 0 }
    }

    /// Draws `prev` blended toward `cur` by `t` (0..=256); `now_ms` drives
    /// the colour drift and beat flashes; `audio` is `None` without live
    /// audio. In IRAM on the device, like the simulation's hot loops.
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.render"))]
    #[inline(never)]
    pub fn render<C: Canvas>(
        &mut self,
        prev: &Snapshot,
        cur: &Snapshot,
        t: u32,
        now_ms: u64,
        audio: Option<&Audio>,
        canvas: &mut C,
    ) {
        let t = t.min(256) as i32;
        let (gain, per_cell) = match audio {
            Some(au) => {
                if au.beats != self.beats {
                    self.beats = au.beats;
                    self.beat_ms = now_ms;
                    self.beat_hue = (self.beat_hue + HUE_PER_BEAT) % HUE;
                }
                let flash = 256 - (now_ms.saturating_sub(self.beat_ms) * 256 / BEAT_MS).min(256) as u32;
                let level = QUIET_GAIN + au.level as u32 * (LOUD_GAIN - QUIET_GAIN) / 255;
                let gain = (level + (256 - level) * flash / 256).min(256);
                (gain, HUE_PER_CELL + au.bass as i32 * HUE_PER_CELL / 255)
            }
            None => (256, HUE_PER_CELL),
        };
        // Hue base: drifting with time, offset per species and by beats.
        let hue0 = ((now_ms % HUE_PERIOD_MS) * HUE as u64 / HUE_PERIOD_MS) as i32
            + cur.hue as i32 * HUE_PER_SPECIES
            + self.beat_hue;
        self.out.next_frame();
        for y in 0..Q {
            for x in 0..Q {
                let i = y * Q + x;
                let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
                let a = (a0 + (a1 - a0) * t / 256) as u32;
                let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
                let g = g0 + (g1 - g0) * t / 256;
                let d = a >> 8;
                let h = hue0 + d as i32 * HUE_PER_DENSITY + self.radius[i] as i32 * per_cell + g * HUE_PER_GROWTH;
                // Bright quickly, white-hot cores.
                let v = ((d * 3 / 2).min(255) * gain) >> 8;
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
