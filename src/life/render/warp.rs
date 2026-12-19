//! Radial warp: the picture breathes (zooms by up to `LENS`, one cycle per
//! `LENS_MS`) and ripples outward (`RIPPLE` cells deep, a wave every
//! `RIPPLE_LENGTH` cells, one wave per `RIPPLE_MS`). Both depend only on the
//! distance from the centre, so the kaleidoscope symmetry holds. With audio,
//! bass zooms in by up to `BASS_ZOOM` and deepens the breathing by up to
//! `1 + BASS_LENS` times; each beat sends a bulge `BEAT_PUSH` cells deep
//! and `BEAT_WAVE_WIDTH` cells wide out from the centre, crossing the panel
//! in `BEAT_WAVE_MS` while it fades.

use super::super::util::sin;
use super::grid::{CENTRE, RSTEPS, radii};
use super::{N, Q, TAU};

const LENS: f32 = 0.12;
const LENS_MS: u64 = 4000;
const RIPPLE: f32 = 1.5;
const RIPPLE_LENGTH: f32 = 12.0;
const RIPPLE_MS: u64 = 1500;
const BASS_ZOOM: f32 = 0.15;
const BASS_LENS: f32 = 2.0;
const BEAT_PUSH: f32 = 3.0;
const BEAT_WAVE_WIDTH: f32 = 5.0;
const BEAT_WAVE_MS: u64 = 600;
/// Centre to corner, in cells.
const REACH: f32 = core::f32::consts::FRAC_1_SQRT_2 * N as f32;
/// Table size: > (centre to corner) · RSTEPS.
const RTABLE: usize = 184;

/// Tabulated per frame over the radius (float sqrt, sin and division are
/// software on the S3).
pub(super) struct Warp {
    /// Distance of each quadrant cell from the panel centre, in 1/`RSTEPS`
    /// cells.
    pub(super) radius: [u8; Q * Q],
    /// Per radius: the factor to scale a cell's offset from the centre by,
    /// and the warped radius in whole cells (for the colour rings).
    table: [(f32, i32); RTABLE],
}

impl Warp {
    pub(super) const EMPTY: Self = Self {
        radius: [0; Q * Q],
        table: [(0.0, 0); RTABLE],
    };

    pub(super) fn start(&mut self) {
        radii(&mut self.radius, CENTRE);
        // `prepare` never sets the centre itself (r = 0).
        self.table[0] = (1.0, 0);
    }

    /// Sets up a frame at `strength` (0..=1), with the smoothed `bass` and
    /// the time since the last beat (`None` without audio).
    pub(super) fn prepare(&mut self, strength: f32, bass: f32, now_ms: u64, beat_age: Option<u64>) {
        let lens = strength
            * (LENS
                * (1.0 + BASS_LENS * bass)
                * sin(TAU * (now_ms % LENS_MS) as f32 / LENS_MS as f32)
                + BASS_ZOOM * bass);
        // The beat's shockwave: where its front is, and how deep it still is.
        let (front, push) = match beat_age {
            Some(age) if age < BEAT_WAVE_MS => {
                let f = age as f32 / BEAT_WAVE_MS as f32;
                (
                    f * (REACH + BEAT_WAVE_WIDTH),
                    strength * BEAT_PUSH * (1.0 - f),
                )
            }
            _ => (0.0, 0.0),
        };
        // Phases reduced in integer ms so they stay precise.
        let phase = TAU * (now_ms % RIPPLE_MS) as f32 / RIPPLE_MS as f32;
        for (j, w) in self.table.iter_mut().enumerate().skip(1) {
            let r = j as f32 / RSTEPS;
            let mut rs =
                r * (1.0 - lens) - strength * RIPPLE * sin(TAU * r / RIPPLE_LENGTH - phase);
            let d = (r - front) / BEAT_WAVE_WIDTH;
            if d.abs() < 1.0 {
                // Smooth bump: sampling nearer the centre pushes the
                // picture outward.
                let b = 1.0 - d * d;
                rs -= push * b * b;
            }
            *w = (rs / r, rs as i32);
        }
    }

    /// Quadrant cell `i`'s offset scale and warped radius.
    #[inline(always)]
    pub(super) fn at(&self, i: usize) -> (f32, i32) {
        self.table[self.radius[i] as usize]
    }
}
