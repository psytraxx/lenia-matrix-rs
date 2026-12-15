//! Kaleido: a second kaleidoscope over the first, six-fold. The panel,
//! turning once per `TURN_MS`, folds into one 30° wedge, which looks at a
//! spot `OFF` cells off the centre of the finished picture, turning the
//! other way once per `SPIN_MS`: creatures become stars. Each beat zooms
//! in by `BEAT_ZOOM` while it echoes, bass by up to `BASS_ZOOM`. Runs over
//! the whole panel (it turns, so it isn't mirror-symmetric), but half a
//! turn changes nothing, so half the panel is enough.

use super::super::util::{cos, sin};
use super::grid::{CENTRE, sample};
use super::{N, Px, Q, TAU};

const TURN_MS: u64 = 18_000;
const SPIN_MS: u64 = 31_000;
const OFF: f32 = 5.0;
const ZOOM: f32 = 0.85;
const BEAT_ZOOM: f32 = 0.15;
const BASS_ZOOM: f32 = 0.1;
/// sin and cos of the wedge, of 4096, doubled (a reflection's).
const SIN30_2: i32 = 4096;
const COS30_2: i32 = 7094;

/// One frame's kaleidoscope.
pub(super) struct Kaleido {
    /// Strength of 256.
    pub(super) strength: u32,
    /// The panel's turn, then the wedge's (with the zoom), as (cos, sin) of
    /// 4096.
    turn: (i32, i32),
    spin: (i32, i32),
}

impl Kaleido {
    pub(super) fn new(strength: f32, bass: f32, echo: f32, now_ms: u64) -> Self {
        let turned = |period: u64, scale: f32| {
            let a = TAU * (now_ms % period) as f32 / period as f32;
            (
                (cos(a) * scale * 4096.0) as i32,
                (sin(a) * scale * 4096.0) as i32,
            )
        };
        Self {
            strength: (strength * 256.0) as u32,
            turn: turned(TURN_MS, 1.0),
            spin: turned(SPIN_MS, ZOOM - BEAT_ZOOM * echo - BASS_ZOOM * bass),
        }
    }

    /// The colour at panel pixel (`x`, `y`) (and the one opposite), from
    /// the finished quadrant `src`.
    #[inline(always)]
    pub(super) fn at(&self, x: usize, y: usize, src: &[Px; Q * Q]) -> Px {
        // Offsets from the centre, in half cells, then 1/256 cells.
        let (dx, dy) = (2 * x as i32 - (N as i32 - 1), 2 * y as i32 - (N as i32 - 1));
        let (c, s) = self.turn;
        // Folded into the first quarter, then about the 30° line.
        let (u, v) = (
            ((c * dx - s * dy) >> 5).abs(),
            ((s * dx + c * dy) >> 5).abs(),
        );
        let over = (v * (COS30_2 / 2) - u * (SIN30_2 / 2)) >> 12;
        let (u, v) = if over > 0 {
            (
                u + ((over * SIN30_2) >> 12),
                (v - ((over * COS30_2) >> 12)).abs(),
            )
        } else {
            (u, v)
        };
        const AT: i32 = ((CENTRE + OFF + N as f32) * 256.0) as i32;
        let (c, s) = self.spin;
        let (r, g, b) = sample(
            src,
            AT + ((c * u - s * v) >> 12),
            AT + ((s * u + c * v) >> 12),
        );
        Px {
            r: r as u8,
            g: g as u8,
            b: b as u8,
        }
    }
}
