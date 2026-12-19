pub mod display_task;
pub mod hub75_task;

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};

use crate::life::ports::{Canvas, Profile};
use crate::{COLS, FBType, PLANES, ROWS};

/// Display adapter: the HUB75 framebuffer. LEDs are linear, so the panel
/// needs gamma; its bit planes set the levels.
impl Canvas for FBType {
    const PROFILE: Profile = Profile {
        gamma: 2.0,
        planes: PLANES as u32,
    };

    #[inline(always)]
    fn set(&mut self, x: i32, y: i32, c: Rgb888) {
        if x < 0 || y < 0 || x >= COLS as i32 || y >= ROWS as i32 {
            return;
        }
        self.set_pixel(Point::new(x, y), c);
    }
}
