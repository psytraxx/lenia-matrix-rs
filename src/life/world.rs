//! The simulation plus a curator: seeds a species, watches it, and when the
//! world dies, boils over, freezes or simply gets old, releases the next
//! species into what is left of it: the old structures dissolve or re-form
//! under the new rules while the colours crossfade.

use super::lenia::{Lenia, Stats};
use super::render::Snapshot;
use super::species::active;
use super::zoo::{Creature, ZOO};
use super::util::Rng;
use super::util::floor;
use super::{KALEIDO, KALEIDO_SCALE, N, Q, STEP_HZ};

const CELLS: f32 = (N * N) as f32;
/// Fade-in from black at boot.
const FADE_STEPS: u32 = STEP_HZ * 2;
/// Palette crossfade from one species to the next.
const BLEND_STEPS: u32 = STEP_HZ * 2;
/// How much of the old world the next species is released into. The old
/// structures dissolve or re-form under the new rules.
pub const RETAIN: f32 = 0.5;
/// Below this total mass the world is dead.
const DEAD_MASS: f32 = 2.0;
/// Above this mean density it has boiled over into noise.
const BOOM_DENSITY: f32 = 0.33;
/// Stillness is judged over windows this long: how much the world changed
/// since the last check, relative to its mass. Per-step motion can't tell a
/// shimmering but stationary pattern from a living one.
const CHECK_STEPS: u32 = STEP_HZ * 2;
/// Change per window, relative to mass, below which the world counts as
/// stationary. Measured: active creatures 0.3-2, settled patterns 0.05-0.15.
/// The kaleidoscope is about the growth phase (0.5-2), so anything calmer
/// than that, including slow churning (0.2-0.5), counts as settled.
const STILL_CHANGE: f32 = if KALEIDO { 0.35 } else { 0.2 };
/// Stationary for this many windows in a row (4 s kaleidoscope, 6 s
/// otherwise) ends a life.
const STILL_CHECKS: u32 = if KALEIDO { 2 } else { 3 };
/// Even a healthy world is replaced after this long, for variety.
pub const MAX_AGE: u32 = STEP_HZ * if KALEIDO { 45 } else { 90 };
/// A seed that is already dead or boiling this early gets an instant retry
/// instead of a fade.
const GRACE_STEPS: u32 = STEP_HZ * 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Dead,
    Boom,
    Still,
    Old,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    FadeIn,
    Alive,
}

pub struct World {
    pub lenia: Lenia,
    rng: Rng,
    species: usize,
    phase: Phase,
    /// Steps in the current life.
    age: u32,
    /// Consecutive stationary windows.
    still: u32,
    /// The world at the last stillness check.
    reference: [u8; N * N],
    /// Display fade, 0..=FADE_STEPS.
    fade: u32,
    /// Palette the colours crossfade from, and progress 0..=BLEND_STEPS.
    palette_from: u8,
    blend: u32,
    /// Lives started by blending into the old world, and how many of those
    /// failed at once and were retried clean (host tuning of `RETAIN`).
    pub blended: u32,
    pub blended_duds: u32,
    /// How the last life ended, and at what age.
    pub last_end: Option<(End, u32)>,
    pub last_stats: Stats,
    /// Pin to one species; `None` cycles through all.
    pub pinned: Option<usize>,
    /// Run this catalogue creature (index into `ZOO`) instead of the
    /// species list (host explorer).
    pub custom: Option<usize>,
}

impl World {
    pub const EMPTY: World = World {
        lenia: Lenia::EMPTY,
        rng: Rng::zero(),
        species: 0,
        phase: Phase::FadeIn,
        age: 0,
        still: 0,
        reference: [0; N * N],
        fade: 0,
        palette_from: 0,
        blend: BLEND_STEPS,
        blended: 0,
        blended_duds: 0,
        last_end: None,
        last_stats: Stats { mass: 0.0, motion: 0.0 },
        pinned: None,
        custom: None,
    };

    /// Starts the first life. Separate from construction so the world can be
    /// built in place in a static.
    pub fn start(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
        let first = self.pinned.unwrap_or(self.rng.range(0, active().len() as i32) as usize);
        self.begin(first, 0.0);
    }

    pub fn species(&self) -> usize {
        self.species
    }

    fn palette(&self) -> u8 {
        active()[self.species].palette
    }

    /// Starts a life of `species`, released into the current world scaled
    /// by `keep` (0 = a clean world).
    fn begin(&mut self, species: usize, keep: f32) {
        self.species = species;
        let (creature, copies) = match self.custom {
            Some(c) => (&ZOO[c], 1),
            None => (creature(active()[species].code), active()[species].copies),
        };
        let mut params = creature.params;
        if KALEIDO {
            params.r *= KALEIDO_SCALE;
        }
        self.lenia.configure(params);
        for a in self.lenia.a.iter_mut() {
            *a *= keep;
        }
        self.release(creature, copies);
        self.age = 0;
        self.still = 0;
    }

    /// Places `copies` of the creature at random spots, each randomly
    /// rotated or mirrored.
    fn release(&mut self, c: &Creature, copies: u8) {
        let a = &mut self.lenia.a;
        // In kaleidoscope mode the pattern is resampled (bilinear) to scale.
        let s = if KALEIDO { KALEIDO_SCALE } else { 1.0 };
        let (sw, sh) = (c.w as usize, c.h as usize);
        let (w, h) = ((sw as f32 * s) as usize + 1, (sh as f32 * s) as usize + 1);
        let src = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x >= sw as i32 || y >= sh as i32 {
                0.0
            } else {
                c.cells[y as usize * sw + x as usize] as f32 / 255.0
            }
        };
        let cell = |x: usize, y: usize| -> f32 {
            if s == 1.0 {
                return src(x as i32, y as i32);
            }
            let (fx, fy) = ((x as f32 + 0.5) / s - 0.5, (y as f32 + 0.5) / s - 0.5);
            let (x0, y0) = (floor(fx), floor(fy));
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i32, y0 as i32);
            let top = src(x0, y0) * (1.0 - tx) + src(x0 + 1, y0) * tx;
            let bottom = src(x0, y0 + 1) * (1.0 - tx) + src(x0 + 1, y0 + 1) * tx;
            top * (1.0 - ty) + bottom * ty
        };
        let (copies, x0, y0) = if KALEIDO {
            // One creature near the middle of the top-left quadrant; the
            // mirrors make the other three.
            let jitter = |r: &mut super::util::Rng| (Q / 2 + N) as i32 + r.range(-6, 7);
            let (cx, cy) = (jitter(&mut self.rng), jitter(&mut self.rng));
            (1, (cx - w as i32 / 2) as usize, (cy - h as i32 / 2) as usize)
        } else {
            let copies = copies.max(1) as usize;
            (copies, self.rng.range(0, N as i32) as usize, self.rng.range(0, N as i32) as usize)
        };
        for k in 0..copies {
            // Spread evenly over the torus (copies that touch fuse and boil
            // over): 2 sit diagonally opposite, 3 on a skewed lattice.
            let skew = if copies == 3 { 2 } else { 1 };
            let ox = x0 + k * N / copies;
            let oy = y0 + (k * skew * N / copies) % N;
            let o = self.rng.next_u32();
            for y in 0..h {
                for x in 0..w {
                    let v = cell(x, y);
                    if v == 0.0 {
                        continue;
                    }
                    // 8 orientations: optional transpose, then flips.
                    let (mut px, mut py) = if o & 1 != 0 { (y, x) } else { (x, y) };
                    let (pw, ph) = if o & 1 != 0 { (h, w) } else { (w, h) };
                    if o & 2 != 0 {
                        px = pw - 1 - px;
                    }
                    if o & 4 != 0 {
                        py = ph - 1 - py;
                    }
                    let i = ((oy + py) % N) * N + (ox + px) % N;
                    a[i] = (a[i] + v).min(1.0);
                }
            }
        }
        self.symmetrize();
    }

    /// Copies the top-left quadrant onto the other three, mirrored. The rule
    /// preserves symmetry exactly in theory; this stops float rounding from
    /// slowly breaking it (Lenia amplifies small differences).
    fn symmetrize(&mut self) {
        if !KALEIDO {
            return;
        }
        let a = &mut self.lenia.a;
        for y in 0..Q {
            for x in 0..Q {
                let v = a[y * N + x];
                a[y * N + N - 1 - x] = v;
                a[(N - 1 - y) * N + x] = v;
                a[(N - 1 - y) * N + N - 1 - x] = v;
            }
        }
    }

    fn next_species(&mut self) -> usize {
        if let Some(p) = self.pinned {
            return p;
        }
        if active().len() < 2 {
            return 0;
        }
        // Any species but the current one.
        let k = self.rng.range(1, active().len() as i32) as usize;
        (self.species + k) % active().len()
    }

    pub fn step(&mut self) {
        let st = self.lenia.step();
        self.symmetrize();
        self.last_stats = st;
        self.age += 1;

        let end = if st.mass < DEAD_MASS {
            Some(End::Dead)
        } else if st.mass > BOOM_DENSITY * CELLS {
            Some(End::Boom)
        } else if self.still >= STILL_CHECKS {
            Some(End::Still)
        } else if self.age >= MAX_AGE {
            Some(End::Old)
        } else {
            None
        };
        if self.age.is_multiple_of(CHECK_STEPS) {
            let mut change = 0u32;
            for (r, &a) in self.reference.iter_mut().zip(self.lenia.a.iter()) {
                let v = (a * 255.0) as u8;
                change += v.abs_diff(*r) as u32;
                *r = v;
            }
            let change = change as f32 / 255.0 / st.mass.max(1.0);
            self.still = if change < STILL_CHANGE { self.still + 1 } else { 0 };
        }

        if self.phase == Phase::FadeIn {
            self.fade += 1;
            if self.fade >= FADE_STEPS {
                self.phase = Phase::Alive;
            }
        }
        if self.blend < BLEND_STEPS {
            self.blend += 1;
        }

        if let Some(e) = end {
            self.last_end = Some((e, self.age));
            if self.age < GRACE_STEPS && matches!(e, End::Dead | End::Boom) {
                // A dud start (also when the old world swamped it): retry on
                // a clean world, colours carry on blending.
                if self.blend < BLEND_STEPS {
                    self.blended_duds += 1;
                }
                self.begin(self.species, 0.0);
            } else {
                // Release the next species into what is left of this one.
                self.palette_from = self.palette();
                self.blend = 0;
                self.blended += 1;
                let s = self.next_species();
                let keep = if e == End::Boom { 0.0 } else { RETAIN };
                self.begin(s, keep);
            }
        }
    }

    /// Writes what the renderer needs (only the top-left quadrant in
    /// kaleidoscope mode: the renderer mirrors it).
    pub fn snapshot(&self, s: &mut Snapshot) {
        let side = if KALEIDO { Q } else { N };
        for y in 0..side {
            for x in 0..side {
                let i = y * N + x;
                s.a[i] = (self.lenia.a[i] * 65535.0) as u16;
                s.g[i] = (self.lenia.growth(i) * 127.0) as i8;
            }
        }
        s.level = (self.fade.min(FADE_STEPS) * 255 / FADE_STEPS) as u8;
        s.palette = self.palette();
        s.palette_from = self.palette_from;
        s.blend = (self.blend * 255 / BLEND_STEPS) as u8;
    }
}

/// Looks up a catalogue creature by code.
pub fn creature(code: &str) -> &'static Creature {
    ZOO.iter().find(|c| c.code == code).expect("unknown creature code")
}
