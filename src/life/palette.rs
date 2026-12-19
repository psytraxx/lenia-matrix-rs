//! Colour palettes: a per-pixel stage after the effects (only the red/cyan
//! anaglyph comes later, so it stays red/cyan), so they colour the finished
//! picture (the trail feedback keeps the natural colours). The director cycles through them like the effects, fading
//! from one to the next ([`Tint`]).
//!
//! Most palettes work from the pixel's value (its brightest channel),
//! which carries the creature's density, beat flashes and loudness; the
//! natural hue is mostly drift and rings.

use super::render::Px;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    /// The psychedelic HSV colours as rendered.
    #[default]
    Natural,
    /// On or off at `BINARY_THRESHOLD`.
    Binary,
    /// Value along a heat scale: black, blue, magenta, orange, white.
    Thermal,
    /// Value from black through deep violet to cyan.
    Duotone,
    /// Three levels per channel: flat pop-art colours.
    Posterize,
    /// Each hue turned to its opposite, brightness kept.
    Complement,
    /// Fluorescent paint under UV light: each hue becomes one of four
    /// inks, on a violet glow that never goes out.
    Blacklight,
    /// Two inks on black: warm hues amber, cold ones cyan.
    Circuit,
}

/// The palettes the director picks from.
pub const PALETTES: &[Palette] = &[
    Palette::Natural,
    Palette::Binary,
    Palette::Thermal,
    Palette::Duotone,
    Palette::Posterize,
    Palette::Complement,
    Palette::Blacklight,
    Palette::Circuit,
];

/// Inks by hue sector, red to yellow first: orange, green, green, cyan,
/// pink, pink.
const INKS: [[u8; 3]; 6] = [
    [255, 115, 0],
    [25, 255, 12],
    [25, 255, 12],
    [0, 230, 255],
    [255, 12, 140],
    [255, 12, 140],
];
/// The violet at black and at `GLOW_AT`; from `INK_AT` on it is all ink.
const DARK: Px = Px { r: 26, g: 0, b: 56 };
const GLOW: Px = Px {
    r: 80,
    g: 0,
    b: 190,
};
const GLOW_AT: u32 = 24;
const INK_AT: u32 = 56;
const CYAN: Px = Px {
    r: 0,
    g: 205,
    b: 235,
};
const AMBER: Px = Px {
    r: 255,
    g: 135,
    b: 0,
};
const BINARY_THRESHOLD: u8 = 60;
/// Gradient stops: value, colour.
const THERMAL: &[(u8, [u8; 3])] = &[
    (0, [0, 0, 0]),
    (64, [0, 0, 170]),
    (128, [190, 0, 160]),
    (192, [255, 120, 0]),
    (255, [255, 255, 200]),
];
const DUOTONE: &[(u8, [u8; 3])] = &[(0, [0, 0, 0]), (120, [100, 0, 180]), (255, [0, 255, 220])];

impl Palette {
    pub fn apply(self, p: Px) -> Px {
        let v = p.r.max(p.g).max(p.b);
        match self {
            Palette::Natural => p,
            Palette::Binary => {
                let b = if v >= BINARY_THRESHOLD { 255 } else { 0 };
                Px { r: b, g: b, b }
            }
            Palette::Thermal => gradient(THERMAL, v),
            Palette::Duotone => gradient(DUOTONE, v),
            Palette::Posterize => {
                let post = |c: u8| [0, 128, 255][((c as u32 + 64) / 128).min(2) as usize];
                Px {
                    r: post(p.r),
                    g: post(p.g),
                    b: post(p.b),
                }
            }
            Palette::Complement => {
                let m = v as u32 + p.r.min(p.g).min(p.b) as u32;
                Px {
                    r: (m - p.r as u32) as u8,
                    g: (m - p.g as u32) as u8,
                    b: (m - p.b as u32) as u8,
                }
            }
            Palette::Circuit => {
                // Red against blue, with a narrow blend between.
                let (warm, v) = (p.r as i32 - p.b as i32, v as i32);
                let ink = blend(
                    CYAN,
                    AMBER,
                    (128 + warm * 512 / v.max(1)).clamp(0, 256) as u32,
                );
                let ch = |c: u8| (c as i32 * v / 255) as u8;
                Px {
                    r: ch(ink.r),
                    g: ch(ink.g),
                    b: ch(ink.b),
                }
            }
            Palette::Blacklight => {
                let sector = match (p.r >= p.g, p.g >= p.b, p.b >= p.r) {
                    (true, true, _) => 0,
                    (false, true, false) => 1,
                    (false, true, true) => 2,
                    (false, false, _) => 3,
                    (true, false, true) => 4,
                    (true, false, false) => 5,
                };
                let v = v as u32;
                let [r, g, b] = INKS[sector].map(|c| (c as u32 * v / 255) as u8);
                let ink = Px { r, g, b };
                if v >= INK_AT {
                    ink
                } else if v >= GLOW_AT {
                    blend(GLOW, ink, (v - GLOW_AT) * 256 / (INK_AT - GLOW_AT))
                } else {
                    blend(DARK, GLOW, v * 256 / GLOW_AT)
                }
            }
        }
    }
}

/// `a` blended toward `b` by `t` (0..=256).
#[inline(always)]
fn blend(a: Px, b: Px, t: u32) -> Px {
    let mix = |x: u8, y: u8| ((x as u32 * (256 - t) + y as u32 * t) >> 8) as u8;
    Px {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
    }
}

fn gradient(stops: &[(u8, [u8; 3])], v: u8) -> Px {
    let i = stops
        .iter()
        .rposition(|s| s.0 <= v)
        .unwrap_or(0)
        .min(stops.len() - 2);
    let ((v0, c0), (v1, c1)) = (stops[i], stops[i + 1]);
    let t = ((v - v0) as u32 * 256 / (v1 - v0) as u32).min(256);
    let mix = |k: usize| ((c0[k] as u32 * (256 - t) + c1[k] as u32 * t) >> 8) as u8;
    Px {
        r: mix(0),
        g: mix(1),
        b: mix(2),
    }
}

/// A fade between two palettes: `t` from 0 (all `from`) to 256 (all `to`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tint {
    pub from: Palette,
    pub to: Palette,
    pub t: u32,
}

impl Tint {
    #[inline(always)]
    pub fn apply(&self, p: Px) -> Px {
        if self.t >= 256 || self.from == self.to {
            return self.to.apply(p);
        }
        blend(self.from.apply(p), self.to.apply(p), self.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_map_colours() {
        let red = Px {
            r: 200,
            g: 40,
            b: 0,
        };
        let black = Px::default();
        assert_eq!(Palette::Natural.apply(red), red);
        assert_eq!(
            Palette::Binary.apply(red),
            Px {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(Palette::Binary.apply(black), black);
        assert_eq!(
            Palette::Complement.apply(red),
            Px {
                r: 0,
                g: 160,
                b: 200
            }
        );
        assert_eq!(Palette::Posterize.apply(red), Px { r: 255, g: 0, b: 0 });
        for p in [Palette::Thermal, Palette::Duotone] {
            assert_eq!(p.apply(black), black);
            assert!(
                p.apply(Px {
                    r: 255,
                    g: 255,
                    b: 255
                })
                .g >= 250
            );
        }
        assert_eq!(Palette::Circuit.apply(black), black);
        assert_eq!(
            Palette::Circuit.apply(Px {
                r: 255,
                g: 40,
                b: 0
            }),
            AMBER
        );
        assert_eq!(
            Palette::Circuit.apply(Px {
                r: 0,
                g: 40,
                b: 255
            }),
            CYAN
        );
        assert_eq!(Palette::Blacklight.apply(black), DARK);
        assert_eq!(
            Palette::Blacklight.apply(red),
            Px {
                r: 200,
                g: 90,
                b: 0
            }
        );
        let half = Tint {
            from: Palette::Natural,
            to: Palette::Binary,
            t: 128,
        };
        assert_eq!(
            half.apply(red),
            Px {
                r: 227,
                g: 147,
                b: 127
            }
        );
    }
}
