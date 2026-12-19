//! Frames to a resizable window.

use std::time::Instant;

use minifb::{Key, Window, WindowOptions};

use crate::Sink;
use crate::leds::{Leds, layout};

pub struct Screen {
    window: Window,
    layout: Vec<u16>,
    pixels: Vec<u32>,
    size: (usize, usize),
}

impl Screen {
    pub fn new(title: &str, side: usize) -> Self {
        let mut window = Window::new(
            title,
            side,
            side,
            WindowOptions {
                resize: true,
                ..Default::default()
            },
        )
        .expect("cannot open a window");
        window.set_target_fps(60);
        Self {
            window,
            layout: Vec::new(),
            pixels: Vec::new(),
            size: (0, 0),
        }
    }
}

impl Sink for Screen {
    /// Frames are drawn as they come; `show` keeps the pace.
    fn next(&mut self) -> Instant {
        Instant::now()
    }

    /// Keeps going until the window closes or Esc is pressed.
    fn show(&mut self, leds: &Leds) -> bool {
        let (w, h) = self.window.get_size();
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) != self.size {
            self.layout = layout(w, h);
            self.pixels = vec![0; w * h];
            self.size = (w, h);
        }
        leds.paint(&self.layout, &mut self.pixels);
        self.window
            .update_with_buffer(&self.pixels, w, h)
            .expect("cannot draw the window");
        self.window.is_open() && !self.window.is_key_down(Key::Escape)
    }
}
