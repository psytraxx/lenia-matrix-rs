//! Display adapter: the 64×64 picture as LED colours, laid out on any
//! surface as round dots like the panel's.

use embedded_graphics::pixelcolor::{Rgb888, RgbColor};

use crate::life::N;
use crate::life::ports::{Canvas, Profile};

/// LED diameter, as a share of the pitch.
const DOT: f32 = 0.8;
/// Between the dots.
const BLACK: u16 = (N * N) as u16;

pub struct Leds {
    /// 0RGB per LED, plus black at `BLACK`.
    colors: Vec<u32>,
}

impl Leds {
    pub fn new() -> Self {
        Self {
            colors: vec![0; N * N + 1],
        }
    }

    /// Fills a surface laid out by [`layout`].
    pub fn paint(&self, layout: &[u16], pixels: &mut [u32]) {
        for (p, &m) in pixels.iter_mut().zip(layout) {
            *p = self.colors[m as usize];
        }
    }
}

impl Canvas for Leds {
    /// Monitors apply their own gamma and show 8 bits.
    const PROFILE: Profile = Profile {
        gamma: 1.0,
        planes: 8,
    };

    fn set(&mut self, x: i32, y: i32, c: Rgb888) {
        if (0..N as i32).contains(&x) && (0..N as i32).contains(&y) {
            self.colors[y as usize * N + x as usize] =
                (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
        }
    }
}

/// For each pixel of a `w`×`h` surface, the LED it shows (or black): the
/// panel centred, as large as fits.
pub fn layout(w: usize, h: usize) -> Vec<u16> {
    let pitch = w.min(h) as f32 / N as f32;
    let (x0, y0) = (
        (w as f32 - pitch * N as f32) / 2.0,
        (h as f32 - pitch * N as f32) / 2.0,
    );
    let r2 = (DOT * pitch / 2.0).powi(2);
    (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 + 0.5 - x0, (i / w) as f32 + 0.5 - y0);
            let (cx, cy) = ((x / pitch).floor(), (y / pitch).floor());
            if !(0.0..N as f32).contains(&cx) || !(0.0..N as f32).contains(&cy) {
                return BLACK;
            }
            let (dx, dy) = (x - (cx + 0.5) * pitch, y - (cy + 0.5) * pitch);
            if dx * dx + dy * dy > r2 {
                return BLACK;
            }
            (cy as usize * N + cx as usize) as u16
        })
        .collect()
}
