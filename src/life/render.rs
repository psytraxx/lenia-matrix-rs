//! Turns snapshots into colours: a per-species palette over density, a glow
//! on the growing front, and a blend between the last two steps.

use super::util::sqrt;
use super::{KALEIDO, N, Q};

/// Psychedelic colour instead of the per-species palettes: full-saturation
/// hue from time, density, distance from the centre and growth.
pub const PSYCHEDELIC: bool = true;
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
/// Hue offset between species (by palette index), crossfaded on blends.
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
use super::canvas::{Canvas, Output};

/// An 8-bit "intended look" colour (before gamma and bit depth).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Px {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Px {
    pub const fn hex(v: u32) -> Self {
        Self { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
    }
}

/// What the renderer needs from one simulation step.
pub struct Snapshot {
    /// Density A in 0..=65535.
    pub a: [u16; N * N],
    /// Growth G in -127..=127.
    pub g: [i8; N * N],
    /// Fade, 0..=255.
    pub level: u8,
    pub palette: u8,
    /// Crossfade from `palette_from` (0) to `palette` (255).
    pub palette_from: u8,
    pub blend: u8,
}

impl Snapshot {
    pub const EMPTY: Snapshot =
        Snapshot { a: [0; N * N], g: [0; N * N], level: 0, palette: 0, palette_from: 0, blend: 255 };
}

/// A palette: colour stops over density 0..=255, plus the glow colour for
/// cells that are growing.
pub struct Palette {
    pub stops: &'static [(u8, Px)],
    pub glow: Px,
}

pub const PALETTES: &[Palette] = &[
    // Abyss: deep-sea blues to ice.
    Palette {
        stops: &[
            (0, Px::hex(0x000000)),
            (40, Px::hex(0x001438)),
            (120, Px::hex(0x0060b0)),
            (200, Px::hex(0x30d0ff)),
            (255, Px::hex(0xe0ffff)),
        ],
        glow: Px::hex(0xff3090),
    },
    // Ember: coals to candlelight.
    Palette {
        stops: &[
            (0, Px::hex(0x000000)),
            (40, Px::hex(0x2a0400)),
            (120, Px::hex(0xa02800)),
            (200, Px::hex(0xff9a20)),
            (255, Px::hex(0xfff2c0)),
        ],
        glow: Px::hex(0x30a0ff),
    },
    // Aurora: deep green to mint.
    Palette {
        stops: &[
            (0, Px::hex(0x000000)),
            (40, Px::hex(0x00261a)),
            (120, Px::hex(0x00a070)),
            (200, Px::hex(0x80ffb0)),
            (255, Px::hex(0xf0fff0)),
        ],
        glow: Px::hex(0xc040ff),
    },
    // Orchid: violet to pink.
    Palette {
        stops: &[
            (0, Px::hex(0x000000)),
            (40, Px::hex(0x220030)),
            (120, Px::hex(0x8a20b0)),
            (200, Px::hex(0xff70d0)),
            (255, Px::hex(0xffe8ff)),
        ],
        glow: Px::hex(0x40ffd0),
    },
    // Gold: amber to pale gold.
    Palette {
        stops: &[
            (0, Px::hex(0x000000)),
            (40, Px::hex(0x241800)),
            (120, Px::hex(0xa07000)),
            (200, Px::hex(0xffd040)),
            (255, Px::hex(0xfffbe0)),
        ],
        glow: Px::hex(0xff4040),
    },
];

/// Gamma for the panel: the palettes are authored in sRGB-ish values.
pub const GAMMA: f32 = 2.0;

/// A palette expanded to one colour per density level.
struct Lut {
    px: [Px; 256],
    glow: Px,
    pal: Option<u8>,
}

impl Lut {
    const EMPTY: Lut = Lut { px: [Px { r: 0, g: 0, b: 0 }; 256], glow: Px { r: 0, g: 0, b: 0 }, pal: None };

    fn build(&mut self, pal: u8) {
        if self.pal == Some(pal) {
            return;
        }
        let p = &PALETTES[pal as usize % PALETTES.len()];
        for (i, c) in self.px.iter_mut().enumerate() {
            let k = p.stops.iter().rposition(|s| s.0 as usize <= i).unwrap_or(0);
            let (x0, c0) = p.stops[k];
            let (x1, c1) = *p.stops.get(k + 1).unwrap_or(&p.stops[k]);
            let span = (x1 as i32 - x0 as i32).max(1);
            let t = (i as i32 - x0 as i32).clamp(0, span);
            let l = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * t / span) as u8;
            *c = Px { r: l(c0.r, c1.r), g: l(c0.g, c1.g), b: l(c0.b, c1.b) };
        }
        self.glow = p.glow;
        self.pal = Some(pal);
    }
}

/// `a` toward `b` by `t` (0..=256).
fn mix_px(a: Px, b: Px, t: u32) -> Px {
    let l = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * t as i32 / 256) as u8;
    Px { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b) }
}

pub struct Renderer {
    out: Output,
    /// Distance of each cell from the panel centre, in cells.
    radius: [u8; N * N],
    /// The current palette and the one it crossfades from.
    lut: Lut,
    lut_from: Lut,
}

impl Renderer {
    pub fn new(planes: u32) -> Self {
        let mut radius = [0u8; N * N];
        for (i, r) in radius.iter_mut().enumerate() {
            let c = (N as f32 - 1.0) / 2.0;
            let (dx, dy) = ((i % N) as f32 - c, (i / N) as f32 - c);
            *r = sqrt(dx * dx + dy * dy) as u8;
        }
        Self { out: Output::new(GAMMA, planes), radius, lut: Lut::EMPTY, lut_from: Lut::EMPTY }
    }

    /// Draws `prev` blended toward `cur` by `t` (0..=256); `now_ms` drives
    /// the psychedelic colour drift. In IRAM on the device, like the
    /// simulation's hot loops.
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
        self.lut.build(cur.palette);
        self.lut_from.build(cur.palette_from);
        let t = t.min(256) as i32;
        // Palette crossfade (0..=256 toward the current palette).
        let b255 = prev.blend as i32 + (cur.blend as i32 - prev.blend as i32) * t / 256;
        let blend = (b255 * 256 / 255) as u32;
        let blending = blend < 256;
        let glow = mix_px(self.lut_from.glow, self.lut.glow, blend);
        // Psychedelic hue base: drifting with time, offset per species and
        // crossfaded between species like the palettes.
        let h_from = cur.palette_from as i32 * HUE_PER_SPECIES;
        let h_to = cur.palette as i32 * HUE_PER_SPECIES;
        let hue0 = ((now_ms % HUE_PERIOD_MS) * HUE as u64 / HUE_PERIOD_MS) as i32
            + h_from
            + (h_to - h_from) * blend as i32 / 256;
        let level = (prev.level as i32 + (cur.level as i32 - prev.level as i32) * t / 256) as u32;
        self.out.next_frame();
        let side = if KALEIDO { Q } else { N };
        for y in 0..side {
            for x in 0..side {
                let i = y * N + x;
                let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
                let a = (a0 + (a1 - a0) * t / 256) as u32;
                let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
                let g = g0 + (g1 - g0) * t / 256;
                let idx = (a >> 8) as usize;
                let px = if PSYCHEDELIC {
                    let h = hue0
                        + idx as i32 * HUE_PER_DENSITY
                        + self.radius[i] as i32 * HUE_PER_CELL
                        + g * HUE_PER_GROWTH;
                    // Bright quickly, white-hot cores.
                    let v = ((idx as u32 * 3 / 2).min(255) * level) >> 8;
                    let s = 255 - (idx as u32).saturating_sub(200) * 2;
                    hsv(h, s, v)
                } else {
                    self.palette_px(idx, g, a, level, blending, blend, glow)
                };
                self.put(canvas, x, y, px);
            }
        }
    }

    /// Palette colour with the growth glow.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn palette_px(&self, idx: usize, g: i32, a: u32, level: u32, blending: bool, blend: u32, glow: Px) -> Px {
        let base = if blending {
            mix_px(self.lut_from.px[idx], self.lut.px[idx], blend)
        } else {
            self.lut.px[idx]
        };
        // Glow where the creature is growing, strongest at its
        // mid-density front.
        let w = if g > 0 { (g as u32 * (a >> 8).min(255 - (a >> 8)) * 2) >> 7 } else { 0 };
        let w = (w.min(255) * level) >> 8;
        let mix = |c: u8, gl: u8| {
            let c = (c as u32 * level) >> 8;
            (c + ((gl as u32 * w) >> 9)).min(255) as u8
        };
        Px { r: mix(base.r, glow.r), g: mix(base.g, glow.g), b: mix(base.b, glow.b) }
    }

    /// Writes one rendered colour (and its mirror images in kaleidoscope
    /// mode).
    #[inline(always)]
    fn put<C: Canvas>(&self, canvas: &mut C, x: usize, y: usize, px: Px) {
        if KALEIDO {
            // One colour, four mirrored pixels (each dithered at its
            // own position).
            let (mx, my) = (N - 1 - x, N - 1 - y);
            for (px_x, px_y) in [(x, y), (mx, y), (x, my), (mx, my)] {
                canvas.set(px_x as i32, px_y as i32, self.out.map(px_x, px_y, px));
            }
        } else {
            canvas.set(x as i32, y as i32, self.out.map(x, y, px));
        }
    }
}
