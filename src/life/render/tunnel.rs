//! Tunnel: flying through a tube whose wall is the world. The angle around
//! the centre picks the place along one axis (once around is the world
//! twice, so the kaleidoscope symmetry holds), the depth (`REACH` over the
//! radius) the place along the other, scrolling by `SPEED` cells per
//! second; bass speeds it up to `1 + BASS_SPEED` times and each beat
//! lunges forward by `BEAT_LUNGE` cells. The far end fades into the dark
//! inside `DARK` cells. Fading in, cells slide from their own place to the
//! tube's.

use super::super::util::atan2;
use super::grid::{CENTRE, RSTEPS};
use super::{N, Q, TAU};

const REACH: f32 = 260.0;
const SPEED: f32 = 14.0;
const BASS_SPEED: f32 = 1.0;
const BEAT_LUNGE: f32 = 3.0;
const DARK: f32 = 20.0;
/// Light left at the far end.
const FAR: f32 = 0.12;

pub(super) struct Tunnel {
    /// Place along the first axis of each quadrant cell, in 1/8 cells.
    around: [u8; Q * Q],
    /// How far the flight has come, in cells.
    flown: f32,
    last_ms: u64,
    /// This frame's.
    strength: f32,
    lunge: f32,
}

impl Tunnel {
    pub(super) const EMPTY: Self = Self {
        around: [0; Q * Q],
        flown: 0.0,
        last_ms: 0,
        strength: 0.0,
        lunge: 0.0,
    };

    pub(super) fn start(&mut self) {
        for (i, a) in self.around.iter_mut().enumerate() {
            let (dx, dy) = ((i % Q) as f32 - CENTRE, (i / Q) as f32 - CENTRE);
            // The quadrant's quarter turn is half the world.
            *a = (atan2(-dx, -dy) / TAU * (4 * Q * 8) as f32) as u8;
        }
    }

    /// Sets up a frame at `strength` (0..=1), with the smoothed `bass` and
    /// the beat's `echo`.
    pub(super) fn prepare(&mut self, strength: f32, bass: f32, echo: f32, now_ms: u64) {
        let dt = now_ms.saturating_sub(self.last_ms).min(100) as f32 / 1000.0;
        self.last_ms = now_ms;
        self.flown += SPEED * (1.0 + BASS_SPEED * bass) * dt;
        if strength == 0.0 {
            self.flown = 0.0;
        } else if strength == 1.0 && self.flown >= N as f32 {
            // Seamless only when fully in: half way, cells slide between
            // the two places.
            self.flown -= N as f32;
        }
        self.strength = strength;
        self.lunge = BEAT_LUNGE * echo;
    }

    /// Where quadrant cell `i`, `radius` 1/`RSTEPS` cells from the centre
    /// and otherwise sampling at (`x`, `y`), samples, and its light of 256.
    #[inline(always)]
    pub(super) fn at(&self, i: usize, radius: u8, x: f32, y: f32) -> (f32, f32, u32) {
        if self.strength == 0.0 {
            return (x, y, 256);
        }
        let r = radius as f32 * (1.0 / RSTEPS);
        let u = self.around[i] as f32 * 0.125 - 0.5;
        let v = REACH / (r + 5.0) + self.flown + self.lunge;
        let light = (r * (1.0 / DARK)).clamp(FAR, 1.0);
        let s = self.strength;
        (
            x + (u - x) * s,
            y + (v - y) * s,
            (256.0 * (1.0 + (light - 1.0) * s)) as u32,
        )
    }
}
