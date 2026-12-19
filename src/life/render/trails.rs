//! Feedback trails: the previous frame, zoomed outward by `TRAIL_ZOOM` per
//! second and faded with time constant `TRAIL_MS`, stays wherever it is
//! brighter than the new picture: glowing afterimages that stream out of
//! the centre. Bass speeds the stream up to `1 + BASS_TRAIL` times; a beat
//! makes trails last up to `1 + BEAT_TRAIL` times longer while it echoes.

use super::grid::{CENTRE, fold};
use super::{Px, Q};

const TRAIL_ZOOM: f32 = 0.25;
const TRAIL_MS: f32 = 400.0;
const BASS_TRAIL: f32 = 3.0;
const BEAT_TRAIL: f32 = 2.0;

pub(super) struct Trails {
    /// The last frame's colours over the quadrant.
    last: [Px; Q * Q],
    /// When it was drawn.
    last_ms: u64,
    /// This frame's zoom, and fade of 256.
    zoom: f32,
    fade: u32,
}

impl Trails {
    pub(super) const EMPTY: Self = Self {
        last: [Px::BLACK; Q * Q],
        last_ms: 0,
        zoom: 0.0,
        fade: 0,
    };

    /// Sets up a frame at `strength` (0..=1), with the smoothed `bass` and
    /// the beat's `echo` (1 on the beat, easing to 0).
    pub(super) fn prepare(&mut self, strength: f32, bass: f32, now_ms: u64, echo: f32) {
        let dt = now_ms.saturating_sub(self.last_ms).min(100) as f32;
        self.last_ms = now_ms;
        self.zoom = 1.0 - TRAIL_ZOOM * (1.0 + BASS_TRAIL * bass) * dt / 1000.0;
        let trail_ms = TRAIL_MS * (1.0 + BEAT_TRAIL * echo);
        self.fade = (256.0 * strength * (1.0 - dt / trail_ms)).max(0.0) as u32;
    }

    /// `px` at quadrant cell (`x`, `y`) over the last frame, sampled nearer
    /// the centre (so it streams outward), faded, wherever it is brighter.
    #[inline(always)]
    pub(super) fn apply(&self, x: usize, y: usize, px: Px) -> Px {
        let fx = ((CENTRE + (x as f32 - CENTRE) * self.zoom) * 256.0) as i32;
        let fy = ((CENTRE + (y as f32 - CENTRE) * self.zoom) * 256.0) as i32;
        let (tx, ty) = (fx & 255, fy & 255);
        let (xa, ya) = ((fx >> 8) as usize, (fy >> 8) as usize);
        let (xb, yb) = (fold(xa as i32 + 1), fold(ya as i32 + 1) * Q);
        let ya = ya * Q;
        let tr = &self.last;
        let (p00, p10, p01, p11) = (tr[xa + ya], tr[xb + ya], tr[xa + yb], tr[xb + yb]);
        let fade = self.fade;
        let ch = |f: fn(&Px) -> u8| {
            let top = f(&p00) as u32 * (256 - tx) as u32 + f(&p10) as u32 * tx as u32;
            let bottom = f(&p01) as u32 * (256 - tx) as u32 + f(&p11) as u32 * tx as u32;
            ((((top * (256 - ty) as u32 + bottom * ty as u32) >> 16) * fade) >> 8) as u8
        };
        Px {
            r: px.r.max(ch(|p| p.r)),
            g: px.g.max(ch(|p| p.g)),
            b: px.b.max(ch(|p| p.b)),
        }
    }

    /// Keeps `frame` as the last frame (and hands back the old buffer to
    /// draw the next one into).
    pub(super) fn keep(&mut self, frame: &mut [Px; Q * Q]) {
        core::mem::swap(&mut self.last, frame);
    }
}
