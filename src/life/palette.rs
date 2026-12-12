//! Colour palettes: a last per-pixel stage after the effects, so they
//! colour the finished picture (the trail feedback keeps the natural
//! colours). The director cycles through them like the effects, fading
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
    /// Photo negative, held to `INVERT_MAX` so the lit background stays
    /// gentle (and the panel's current sane).
    Invert,
    /// Monochrome by value.
    Grey,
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
}

/// The palettes the director picks from.
pub const PALETTES: &[Palette] = &[
    Palette::Natural,
    Palette::Invert,
    Palette::Grey,
    Palette::Binary,
    Palette::Thermal,
    Palette::Duotone,
    Palette::Posterize,
    Palette::Complement,
];

const INVERT_MAX: u32 = 160;
const BINARY_THRESHOLD: u8 = 60;
/// Gradient stops: value, colour.
const THERMAL: &[(u8, [u8; 3])] =
    &[(0, [0, 0, 0]), (64, [0, 0, 170]), (128, [190, 0, 160]), (192, [255, 120, 0]), (255, [255, 255, 200])];
const DUOTONE: &[(u8, [u8; 3])] = &[(0, [0, 0, 0]), (120, [100, 0, 180]), (255, [0, 255, 220])];

impl Palette {
    pub fn apply(self, p: Px) -> Px {
        let v = p.r.max(p.g).max(p.b);
        match self {
            Palette::Natural => p,
            Palette::Invert => {
                let inv = |c: u8| ((255 - c as u32) * INVERT_MAX / 255) as u8;
                Px { r: inv(p.r), g: inv(p.g), b: inv(p.b) }
            }
            Palette::Grey => Px { r: v, g: v, b: v },
            Palette::Binary => {
                let b = if v >= BINARY_THRESHOLD { 255 } else { 0 };
                Px { r: b, g: b, b }
            }
            Palette::Thermal => gradient(THERMAL, v),
            Palette::Duotone => gradient(DUOTONE, v),
            Palette::Posterize => {
                let post = |c: u8| [0, 128, 255][((c as u32 + 64) / 128).min(2) as usize];
                Px { r: post(p.r), g: post(p.g), b: post(p.b) }
            }
            Palette::Complement => {
                let m = v as u32 + p.r.min(p.g).min(p.b) as u32;
                Px { r: (m - p.r as u32) as u8, g: (m - p.g as u32) as u8, b: (m - p.b as u32) as u8 }
            }
        }
    }
}

fn gradient(stops: &[(u8, [u8; 3])], v: u8) -> Px {
    let i = stops.iter().rposition(|s| s.0 <= v).unwrap_or(0).min(stops.len() - 2);
    let ((v0, c0), (v1, c1)) = (stops[i], stops[i + 1]);
    let t = ((v - v0) as u32 * 256 / (v1 - v0) as u32).min(256);
    let mix = |k: usize| ((c0[k] as u32 * (256 - t) + c1[k] as u32 * t) >> 8) as u8;
    Px { r: mix(0), g: mix(1), b: mix(2) }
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
        let (a, b, t) = (self.from.apply(p), self.to.apply(p), self.t);
        let mix = |x: u8, y: u8| ((x as u32 * (256 - t) + y as u32 * t) >> 8) as u8;
        Px { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_map_colours() {
        let red = Px { r: 200, g: 40, b: 0 };
        let black = Px::default();
        assert_eq!(Palette::Natural.apply(red), red);
        assert_eq!(Palette::Grey.apply(red), Px { r: 200, g: 200, b: 200 });
        assert_eq!(Palette::Binary.apply(red), Px { r: 255, g: 255, b: 255 });
        assert_eq!(Palette::Binary.apply(black), black);
        assert_eq!(Palette::Invert.apply(black), Px { r: 160, g: 160, b: 160 });
        assert_eq!(Palette::Complement.apply(red), Px { r: 0, g: 160, b: 200 });
        assert_eq!(Palette::Posterize.apply(red), Px { r: 255, g: 0, b: 0 });
        for p in [Palette::Thermal, Palette::Duotone] {
            assert_eq!(p.apply(black), black);
            assert!(p.apply(Px { r: 255, g: 255, b: 255 }).g >= 250);
        }
        let half = Tint { from: Palette::Natural, to: Palette::Grey, t: 128 };
        assert_eq!(half.apply(red), Px { r: 200, g: 120, b: 100 });
    }
}
