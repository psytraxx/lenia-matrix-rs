//! The simulation plus a curator: seeds a species, and after a fixed scene
//! length (or when the world dies or boils over) releases the next species
//! into what is left of it: the old structures dissolve or re-form under the
//! new rules while the colours crossfade.

use super::lenia::Lenia;
use super::render::Snapshot;
use super::species::SPECIES;
use super::util::{Rng, floor};
use super::zoo::{Creature, ZOO};
use super::{N, Q, SCALE, SLOWDOWN, STEP_HZ};

const CELLS: f32 = (N * N) as f32;
/// Fade-in from black at boot.
const FADE_STEPS: u32 = STEP_HZ * 2;
/// Colour crossfade from one species to the next.
const BLEND_STEPS: u32 = STEP_HZ * 2;
/// How much of the old world the next species is released into.
pub const RETAIN: f32 = 0.5;
/// Below this total mass the world is dead.
const DEAD_MASS: f32 = 2.0;
/// Above this mean density it has boiled over into noise.
const BOOM_DENSITY: f32 = 0.33;
/// Scene length. The show is the busy growth phase, which lasts about 4-8 s
/// at `SLOWDOWN` 3 and is mostly calm by 10 s.
pub const SCENE_STEPS: u32 = STEP_HZ * 12;
/// A seed that is already dead or boiling this early is retried at once.
const GRACE_STEPS: u32 = STEP_HZ * 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Dead,
    Boom,
    Done,
}

pub struct World {
    pub lenia: Lenia,
    rng: Rng,
    species: usize,
    /// Steps in the current scene.
    age: u32,
    /// Boot fade, 0..=FADE_STEPS.
    fade: u32,
    /// Species the colours crossfade from, and progress 0..=BLEND_STEPS.
    from: usize,
    blend: u32,
    /// How the last scene ended, and at what age.
    pub last_end: Option<(End, u32)>,
    /// Pin to one species; `None` cycles through all (host tools).
    pub pinned: Option<usize>,
}

impl World {
    pub const EMPTY: World = World {
        lenia: Lenia::EMPTY,
        rng: Rng::zero(),
        species: 0,
        age: 0,
        fade: 0,
        from: 0,
        blend: BLEND_STEPS,
        last_end: None,
        pinned: None,
    };

    /// Starts the first scene. Separate from construction so the world can
    /// be built in place in a static.
    pub fn start(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
        let first = self.pinned.unwrap_or(self.rng.range(0, SPECIES.len() as i32) as usize);
        self.from = first;
        self.begin(first, 0.0);
    }

    pub fn species(&self) -> usize {
        self.species
    }

    /// Starts a scene of `species`, released into the current world scaled
    /// by `keep` (0 = a clean world).
    fn begin(&mut self, species: usize, keep: f32) {
        self.species = species;
        let c = creature(SPECIES[species].code);
        let mut params = c.params;
        params.r *= SCALE;
        params.t *= SLOWDOWN;
        self.lenia.configure(params);
        for a in self.lenia.a.iter_mut() {
            *a *= keep;
        }
        self.release(c);
        self.age = 0;
    }

    /// Places the creature, scaled by `SCALE` (bilinear) and randomly
    /// rotated or mirrored, near the middle of the top-left quadrant; the
    /// mirrors make the other three.
    fn release(&mut self, c: &Creature) {
        let (sw, sh) = (c.w as usize, c.h as usize);
        let (w, h) = ((sw as f32 * SCALE) as usize + 1, (sh as f32 * SCALE) as usize + 1);
        let src = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x >= sw as i32 || y >= sh as i32 {
                0.0
            } else {
                c.cells[y as usize * sw + x as usize] as f32 / 255.0
            }
        };
        let cell = |x: usize, y: usize| -> f32 {
            let (fx, fy) = ((x as f32 + 0.5) / SCALE - 0.5, (y as f32 + 0.5) / SCALE - 0.5);
            let (x0, y0) = (floor(fx), floor(fy));
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i32, y0 as i32);
            let top = src(x0, y0) * (1.0 - tx) + src(x0 + 1, y0) * tx;
            let bottom = src(x0, y0 + 1) * (1.0 - tx) + src(x0 + 1, y0 + 1) * tx;
            top * (1.0 - ty) + bottom * ty
        };
        let jitter = |r: &mut Rng| (Q / 2 + N) as i32 + r.range(-6, 7);
        let ox = (jitter(&mut self.rng) - w as i32 / 2) as usize;
        let oy = (jitter(&mut self.rng) - h as i32 / 2) as usize;
        let o = self.rng.next_u32();
        let a = &mut self.lenia.a;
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
        self.symmetrize();
    }

    /// Copies the top-left quadrant onto the other three, mirrored. The rule
    /// preserves symmetry exactly in theory; this stops float rounding from
    /// slowly breaking it (Lenia amplifies small differences).
    fn symmetrize(&mut self) {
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
        // Any species but the current one.
        let k = self.rng.range(1, SPECIES.len() as i32) as usize;
        (self.species + k) % SPECIES.len()
    }

    pub fn step(&mut self) {
        let mass = self.lenia.step();
        self.symmetrize();
        self.age += 1;
        self.fade = (self.fade + 1).min(FADE_STEPS);
        self.blend = (self.blend + 1).min(BLEND_STEPS);

        let end = if mass < DEAD_MASS {
            End::Dead
        } else if mass > BOOM_DENSITY * CELLS {
            End::Boom
        } else if self.age >= SCENE_STEPS {
            End::Done
        } else {
            return;
        };
        self.last_end = Some((end, self.age));
        if self.age < GRACE_STEPS && end != End::Done {
            // A dud start (also when the old world swamped it): retry on a
            // clean world, colours carry on blending.
            self.begin(self.species, 0.0);
        } else {
            // Release the next species into what is left of this one.
            self.from = self.species;
            self.blend = 0;
            let s = self.next_species();
            self.begin(s, if end == End::Boom { 0.0 } else { RETAIN });
        }
    }

    /// Writes what the renderer needs: the top-left quadrant (the renderer
    /// mirrors it).
    pub fn snapshot(&self, s: &mut Snapshot) {
        for y in 0..Q {
            for x in 0..Q {
                let i = y * N + x;
                s.a[y * Q + x] = (self.lenia.a[i] * 65535.0) as u16;
                s.g[y * Q + x] = (self.lenia.growth(i) * 127.0) as i8;
            }
        }
        s.level = (self.fade * 255 / FADE_STEPS) as u8;
        s.hue = SPECIES[self.species].hue;
        s.hue_from = SPECIES[self.from].hue;
        s.blend = (self.blend * 255 / BLEND_STEPS) as u8;
    }
}

/// Looks up a catalogue creature by code.
pub fn creature(code: &str) -> &'static Creature {
    ZOO.iter().find(|c| c.code == code).expect("unknown creature code")
}
