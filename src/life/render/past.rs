//! Slit-scan: the further from the centre, the older the picture, so
//! whatever happens in the middle travels outward as rings through time.
//! The creatures lag by `LAG_MS` per 1/`RSTEPS` cell, over slices of the
//! world kept every `SLICE_MS` and blended between; the light (hue and
//! brightness, so beats) lags by the shorter `LIGHT_LAG_MS`. Strength
//! scales the lag, so time unrolls from the centre and back.

use super::{Field, Q};

const LAG_MS: u32 = 18;
const SLICE_MS: u32 = 512;
/// Enough for the corner's lag.
const SLICES: usize = 8;
const LIGHT_LAG_MS: u32 = 5;
const LIGHT_SLOT_MS: u64 = 32;
const LIGHT_SLOTS: usize = 32;

/// The base hue and the brightness (of 256) of a moment.
pub(super) type Light = (i32, u32);

pub(super) struct Past {
    /// Densities over the quadrant, 4 bits a cell to spare RAM, a ring of
    /// slices ending at `newest`, taken at `taken_ms`.
    slices: [[u8; Q * Q / 2]; SLICES],
    newest: usize,
    taken_ms: u64,
    /// The light of each recent `LIGHT_SLOT_MS`, a ring by time.
    light: [(i16, u16); LIGHT_SLOTS],
    slot: u64,
}

impl Past {
    pub(super) const EMPTY: Self = Self {
        slices: [[0; Q * Q / 2]; SLICES],
        newest: 0,
        taken_ms: 0,
        light: [(0, 0); LIGHT_SLOTS],
        slot: 0,
    };

    /// Remembers this frame's `field` and `light`, then turns `field` into
    /// the lagging one at `strength` (0..=1), given each cell's distance
    /// from the centre (1/`RSTEPS` cells).
    #[inline(never)]
    pub(super) fn pass(
        &mut self,
        strength: f32,
        now_ms: u64,
        light: Light,
        radius: &[u8; Q * Q],
        field: &mut Field,
    ) {
        let slot = now_ms / LIGHT_SLOT_MS;
        for s in (self.slot + 1).max(slot.saturating_sub(LIGHT_SLOTS as u64 - 1))..=slot {
            self.light[s as usize % LIGHT_SLOTS] = (light.0 as i16, light.1 as u16);
        }
        self.slot = slot;
        if now_ms.saturating_sub(self.taken_ms) >= SLICE_MS as u64 {
            self.newest = (self.newest + 1) % SLICES;
            self.taken_ms = now_ms;
            for (b, two) in self.slices[self.newest]
                .iter_mut()
                .zip(field.as_chunks::<2>().0)
            {
                let level = |d: i16| (d.clamp(0, 255) as u32 * 15 + 127) / 255;
                *b = (level(two[0].0) | level(two[1].0) << 4) as u8;
            }
        }
        let lag = (strength * (LAG_MS * 256) as f32) as u32;
        if lag == 0 {
            return;
        }
        let since = (now_ms - self.taken_ms) as u32;
        for (i, f) in field.iter_mut().enumerate() {
            let back = (radius[i] as u32 * lag) >> 8;
            // Between now and the newest slice, or between two slices.
            let (young, old, t) = if back < since {
                (f.0 as u32, self.density(0, i), back * 256 / since)
            } else {
                let k = (back - since) / SLICE_MS;
                (
                    self.density(k, i),
                    self.density(k + 1, i),
                    (back - since) % SLICE_MS * 256 / SLICE_MS,
                )
            };
            f.0 = ((young * (256 - t) + old * t) >> 8) as i16;
        }
    }

    /// Density (0..=255) of cell `i` in the `k`th newest slice.
    #[inline(always)]
    fn density(&self, k: u32, i: usize) -> u32 {
        let slice = &self.slices[(self.newest + SLICES - (k as usize).min(SLICES - 1)) % SLICES];
        (slice[i / 2] as u32 >> (4 * (i & 1)) & 15) * 17
    }

    /// The light `cells` from the centre at `strength`, `now` being this
    /// frame's.
    pub(super) fn light(&self, strength: f32, cells: usize, now: Light) -> Light {
        let back = (strength * cells as f32 * 4.0 * LIGHT_LAG_MS as f32) as u64 / LIGHT_SLOT_MS;
        if back == 0 {
            return now;
        }
        let (hue, gain) = self.light[self.slot.saturating_sub(back) as usize % LIGHT_SLOTS];
        (hue as i32, gain as u32)
    }
}
