//! Turns snapshots into colours: a per-species palette over density, a glow
//! on the growing front, and a blend between the last two steps.

use super::N;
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
}

impl Snapshot {
    pub const EMPTY: Snapshot = Snapshot { a: [0; N * N], g: [0; N * N], level: 0, palette: 0 };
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

pub struct Renderer {
    out: Output,
    /// Palette expanded to one colour per density level.
    lut: [Px; 256],
    lut_for: Option<u8>,
}

impl Renderer {
    pub fn new(planes: u32) -> Self {
        Self { out: Output::new(GAMMA, planes), lut: [Px::default(); 256], lut_for: None }
    }

    fn build_lut(&mut self, pal: u8) {
        let p = &PALETTES[pal as usize % PALETTES.len()];
        for (i, c) in self.lut.iter_mut().enumerate() {
            let k = p.stops.iter().rposition(|s| s.0 as usize <= i).unwrap_or(0);
            let (x0, c0) = p.stops[k];
            let (x1, c1) = *p.stops.get(k + 1).unwrap_or(&p.stops[k]);
            let span = (x1 as i32 - x0 as i32).max(1);
            let t = (i as i32 - x0 as i32).clamp(0, span);
            let l = |a: u8, b: u8| (a as i32 + (b as i32 - a as i32) * t / span) as u8;
            *c = Px { r: l(c0.r, c1.r), g: l(c0.g, c1.g), b: l(c0.b, c1.b) };
        }
        self.lut_for = Some(pal);
    }

    /// Draws `prev` blended toward `cur` by `t` (0..=256). In IRAM on the
    /// device, like the simulation's hot loops.
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.render"))]
    #[inline(never)]
    pub fn render<C: Canvas>(&mut self, prev: &Snapshot, cur: &Snapshot, t: u32, canvas: &mut C) {
        if self.lut_for != Some(cur.palette) {
            self.build_lut(cur.palette);
        }
        let glow = PALETTES[cur.palette as usize % PALETTES.len()].glow;
        let t = t.min(256) as i32;
        let level = (prev.level as i32 + (cur.level as i32 - prev.level as i32) * t / 256) as u32;
        self.out.next_frame();
        for y in 0..N {
            for x in 0..N {
                let i = y * N + x;
                let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
                let a = (a0 + (a1 - a0) * t / 256) as u32;
                let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
                let g = g0 + (g1 - g0) * t / 256;
                let base = self.lut[(a >> 8) as usize];
                // Glow where the creature is growing, strongest at its
                // mid-density front.
                let w = if g > 0 { (g as u32 * (a >> 8).min(255 - (a >> 8)) * 2) >> 7 } else { 0 };
                let w = (w.min(255) * level) >> 8;
                let mix = |c: u8, gl: u8| {
                    let c = (c as u32 * level) >> 8;
                    (c + ((gl as u32 * w) >> 9)).min(255) as u8
                };
                let px = Px { r: mix(base.r, glow.r), g: mix(base.g, glow.g), b: mix(base.b, glow.b) };
                canvas.set(x as i32, y as i32, self.out.map(x, y, px));
            }
        }
    }
}
