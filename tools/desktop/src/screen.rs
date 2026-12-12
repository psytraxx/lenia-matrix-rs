//! Display adapter: a resizable window showing the 64×64 picture as round
//! LED dots, like the panel.

use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use minifb::{Key, Window, WindowOptions};

use crate::life::N;
use crate::life::ports::{Canvas, Profile};

/// LED diameter, as a share of the pitch.
const DOT: f32 = 0.8;
/// Between the dots.
const BLACK: usize = N * N;

pub struct Screen {
    window: Window,
    /// The frame being drawn, 0RGB per LED, plus black at `BLACK`.
    leds: Vec<u32>,
    /// For each window pixel, the LED it shows (or `BLACK`); rebuilt on
    /// resize.
    map: Vec<u16>,
    pixels: Vec<u32>,
    size: (usize, usize),
}

impl Screen {
    pub fn new(title: &str, side: usize) -> Self {
        let mut window = Window::new(title, side, side, WindowOptions { resize: true, ..Default::default() })
            .expect("cannot open a window");
        window.set_target_fps(60);
        Self { window, leds: vec![0; N * N + 1], map: Vec::new(), pixels: Vec::new(), size: (0, 0) }
    }

    /// Whether to keep going: the window is open and Esc not pressed.
    pub fn is_open(&self) -> bool {
        self.window.is_open() && !self.window.is_key_down(Key::Escape)
    }

    /// Shows the frame drawn so far (waits for the frame rate).
    pub fn present(&mut self) {
        let size = self.window.get_size();
        if size != self.size {
            self.layout(size);
        }
        for (p, &m) in self.pixels.iter_mut().zip(&self.map) {
            *p = self.leds[m as usize];
        }
        let (w, h) = self.size;
        self.window.update_with_buffer(&self.pixels, w, h).expect("cannot draw the window");
    }

    /// Centres the panel in a `w`×`h` window as large as fits.
    fn layout(&mut self, (w, h): (usize, usize)) {
        let (w, h) = (w.max(1), h.max(1));
        let pitch = w.min(h) as f32 / N as f32;
        let (x0, y0) = ((w as f32 - pitch * N as f32) / 2.0, (h as f32 - pitch * N as f32) / 2.0);
        let r2 = (DOT * pitch / 2.0).powi(2);
        self.map = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 + 0.5 - x0, (i / w) as f32 + 0.5 - y0);
                let (cx, cy) = ((x / pitch).floor(), (y / pitch).floor());
                if !(0.0..N as f32).contains(&cx) || !(0.0..N as f32).contains(&cy) {
                    return BLACK as u16;
                }
                let (dx, dy) = (x - (cx + 0.5) * pitch, y - (cy + 0.5) * pitch);
                if dx * dx + dy * dy > r2 {
                    return BLACK as u16;
                }
                (cy as usize * N + cx as usize) as u16
            })
            .collect();
        self.pixels = vec![0; w * h];
        self.size = (w, h);
    }
}

impl Canvas for Screen {
    /// Monitors apply their own gamma and show 8 bits.
    const PROFILE: Profile = Profile { gamma: 1.0, planes: 8 };

    fn set(&mut self, x: i32, y: i32, c: Rgb888) {
        if (0..N as i32).contains(&x) && (0..N as i32).contains(&y) {
            self.leds[y as usize * N + x as usize] =
                (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
        }
    }
}
