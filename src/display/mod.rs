pub mod display_task;
pub mod hub75_task;

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};

use crate::{COLS, FBType, ROWS, life::canvas::Canvas};

impl Canvas for FBType {
    #[inline(always)]
    fn set(&mut self, x: i32, y: i32, c: Rgb888) {
        if x < 0 || y < 0 || x >= COLS as i32 || y >= ROWS as i32 {
            return;
        }
        self.set_pixel(Point::new(x, y), c);
    }
}
