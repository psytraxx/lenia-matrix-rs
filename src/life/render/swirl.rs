//! Swirl, in quadrant coordinates (so the mirrors make four vortices,
//! turning alternately): cells twist about the quadrant's centre by up to
//! `SWIRL` radians, fading out at `SWIRL_RADIUS` cells, swinging back and
//! forth once per `SWIRL_MS`; bass twists up to `1 + BASS_SWIRL` times
//! harder.

use super::super::util::{cos, sin};
use super::grid::{RSTEPS, radii};
use super::{Q, TAU};

const SWIRL: f32 = 1.2;
const SWIRL_RADIUS: f32 = 18.0;
const SWIRL_MS: u64 = 6000;
const BASS_SWIRL: f32 = 1.0;
/// Table size: > (quadrant centre to corner) · RSTEPS.
const QTABLE: usize = 92;
/// The quadrant's centre, in cells.
pub(super) const QCENTRE: f32 = (Q as f32 - 1.0) / 2.0;

pub(super) struct Swirl {
    /// Distance of each quadrant cell from the quadrant's centre, in
    /// 1/`RSTEPS` cells.
    radius: [u8; Q * Q],
    /// The turn by that distance, as (cos, sin).
    table: [(f32, f32); QTABLE],
}

impl Swirl {
    pub(super) const EMPTY: Self = Self {
        radius: [0; Q * Q],
        table: [(0.0, 0.0); QTABLE],
    };

    pub(super) fn start(&mut self) {
        radii(&mut self.radius, QCENTRE);
    }

    /// Sets up a frame at `strength` (0..=1) with the smoothed `bass`.
    pub(super) fn prepare(&mut self, strength: f32, bass: f32, now_ms: u64) {
        let twist = strength
            * SWIRL
            * (1.0 + BASS_SWIRL * bass)
            * sin(TAU * (now_ms % SWIRL_MS) as f32 / SWIRL_MS as f32);
        for (j, s) in self.table.iter_mut().enumerate() {
            let f = (1.0 - j as f32 / RSTEPS / SWIRL_RADIUS).max(0.0);
            let a = twist * f * f;
            *s = (cos(a), sin(a));
        }
    }

    /// Quadrant cell (`x`, `y`) turned about the quadrant's centre.
    #[inline(always)]
    pub(super) fn at(&self, x: usize, y: usize) -> (f32, f32) {
        let (cs, sn) = self.table[self.radius[y * Q + x] as usize];
        let (qx, qy) = (x as f32 - QCENTRE, y as f32 - QCENTRE);
        (QCENTRE + qx * cs - qy * sn, QCENTRE + qx * sn + qy * cs)
    }
}
