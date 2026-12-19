//! Colour mapping for a display: gamma and bit depth as its
//! [`Profile`] says, dithered in between.

use embedded_graphics::pixelcolor::Rgb888;

use super::ports::Profile;
use super::render::Px;
use super::util::powf;

/// Fractional bits kept in the LUT below one 8-bit level.
const FX: u32 = 4;
/// Values below this many panel steps are rounded instead of dithered: at the
/// darkest levels neighbouring steps differ by 30-100 % in light, so
/// dithering there reads as shimmer rather than smoothness.
const DITHER_FROM_STEPS: u32 = 3;
/// 4×4 ordered-dither thresholds (each value 0..16 once per tile).
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
/// Per-frame threshold rotation; odd, so each pixel visits all 16 thresholds
/// every 16 frames, spread out rather than in order.
const ROTATE: u32 = 7;

/// Maps "intended look" colours to what the display gets: gamma (LEDs are
/// linear, eyes are not) and the levels its bit planes can show, spatio-temporally dithered in between so gradients look ~8-bit.
///
/// Brightness is not applied here: the device dims via the framebuffer's OE
/// window, which keeps every level usable.
pub struct Output {
    /// Gamma-corrected value per input, in 1/2^FX of an 8-bit level.
    lut: [u16; 256],
    /// log2 of one panel step in LUT units.
    shift: u32,
    /// Highest 8-bit value the planes can show.
    max: u32,
    rot: u32,
}

impl Output {
    pub const EMPTY: Self = Self {
        lut: [0; 256],
        shift: 0,
        max: 0,
        rot: 0,
    };

    pub fn start(&mut self, Profile { gamma, planes }: Profile) {
        let planes = planes.clamp(1, 8);
        let shift = 8 - planes + FX;
        let step = 1u32 << shift;
        for (i, v) in self.lut.iter_mut().enumerate() {
            let mut lin = (powf(i as f32 / 255.0, gamma) * (255 << FX) as f32 + 0.5) as u32;
            if i < 24 {
                // Very small channels stay off, so dark colours don't pick up
                // a tint from a near-zero channel.
                lin = 0;
            } else if lin < step {
                // Faint but meant-to-be-visible values never vanish.
                lin = step;
            }
            *v = lin as u16;
        }
        self.shift = shift;
        self.max = 256 - (1 << (8 - planes));
    }

    /// Advances the dither pattern; call once per displayed frame.
    pub fn next_frame(&mut self) {
        self.rot = self.rot.wrapping_add(ROTATE);
    }

    #[inline(always)]
    fn level(&self, v: u8, thr: u32) -> u8 {
        let l = self.lut[v as usize] as u32;
        let t = if l < DITHER_FROM_STEPS << self.shift {
            1 << (self.shift - 1)
        } else {
            thr
        };
        (((l + t) >> self.shift) << (self.shift - FX)).min(self.max) as u8
    }

    /// Maps one pixel. One threshold for all three channels, so the dither
    /// never shifts the hue, only the brightness.
    #[inline(always)]
    pub fn map(&self, x: usize, y: usize, p: Px) -> Rgb888 {
        let b = (BAYER[y & 3][x & 3] as u32 + self.rot) & 15;
        let thr = ((2 * b + 1) << self.shift) >> 5;
        Rgb888::new(
            self.level(p.r, thr),
            self.level(p.g, thr),
            self.level(p.b, thr),
        )
    }
}
