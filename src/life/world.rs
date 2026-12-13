//! The simulation plus a curator: seeds a species, and when its growth has
//! settled (or the world dies or boils over) releases the next species
//! into what is left of it: the old structures dissolve or re-form under the
//! new rules.

use super::audio::Audio;
use super::lenia::Lenia;
use super::render::Snapshot;
use super::species::SPECIES;
use super::util::{Rng, floor};
use super::zoo::{Creature, ZOO};
use super::{N, Q, SCALE, SLOWDOWN, STEP_HZ};

const CELLS: f32 = (N * N) as f32;
/// How much of the old world the next species is released into.
pub const RETAIN: f32 = 0.5;
/// Below this total mass the world is dead.
const DEAD_MASS: f32 = 2.0;
/// Above this mean density it has boiled over into noise.
const BOOM_DENSITY: f32 = 0.33;
/// The world counts as settled when it changes less than `STILL_CHANGE`
/// (relative to its mass) over a `CHECK_STEPS` window. Measured: growth
/// phases change 25-250% per 0.5 s and last 2.5-9 s, then drop below 10%
/// within a window or two.
const CHECK_STEPS: u32 = STEP_HZ / 2;
const STILL_CHANGE: f32 = 0.1;
/// Audio: Lenia time runs slower when quiet and faster when loud (`speed`
/// from `QUIET_SPEED` to `LOUD_SPEED`); a settled scene waits up to
/// `BEAT_WAIT_STEPS` for a beat to switch on.
const QUIET_SPEED: f32 = 0.6;
const LOUD_SPEED: f32 = 2.0;
const BEAT_WAIT_STEPS: u32 = STEP_HZ;
/// Safety net for worlds that never settle (oscillators): rarely reached.
pub const SCENE_STEPS: u32 = STEP_HZ * 12;
/// Creatures released per quadrant at each change, at random spots: several
/// growth fronts that meet and collide (and with their reflections). Fewer
/// when they would push the mean density past `SEED_DENSITY`.
const SEEDS: u32 = 3;
const SEED_DENSITY: f32 = 0.15;
/// A seed that is already dead or boiling this early is retried at once.
const GRACE_STEPS: u32 = STEP_HZ;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Dead,
    Boom,
    /// Growth has settled.
    Still,
    /// Hit `SCENE_STEPS`.
    Done,
    /// Ended from outside ([`World::skip`]).
    Skipped,
}

pub struct World {
    pub lenia: Lenia,
    rng: Rng,
    species: usize,
    /// Steps in the current scene.
    age: u32,
    /// Steps a settled scene has waited for a beat, 0 = not settled.
    waiting: u32,
    /// Beats seen.
    beats: u32,
    /// The top-left quadrant at the last check, as 0..=255.
    reference: [u8; Q * Q],
    /// How the last scene ended, and at what age.
    pub last_end: Option<(End, u32)>,
    /// Pin to one species; `None` cycles through all (host tools).
    pub pinned: Option<usize>,
    /// End the scene at the next step.
    skip: bool,
}

impl World {
    pub const EMPTY: World = World {
        lenia: Lenia::EMPTY,
        rng: Rng::zero(),
        species: 0,
        age: 0,
        waiting: 0,
        beats: 0,
        reference: [0; Q * Q],
        last_end: None,
        pinned: None,
        skip: false,
    };

    /// Starts the first scene. Separate from construction so the world can
    /// be built in place in a static.
    pub fn start(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
        let first = self.pinned.unwrap_or(self.rng.range(0, SPECIES.len() as i32) as usize);
        self.begin(first, 0.0);
    }

    /// Ends the scene at the next step: the next species comes in as if
    /// this one had settled.
    pub fn skip(&mut self) {
        self.skip = true;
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
        self.waiting = 0;
        self.settled(0.0);
    }

    /// Places up to `SEEDS` copies of the creature, scaled by `SCALE`
    /// (bilinear) and randomly rotated or mirrored, at random spots in the
    /// top-left quadrant; the mirrors make the other three.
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
        // Each copy adds about its own mass in each of the 4 quadrants.
        let mut copy_mass = 0.0;
        for y in 0..h {
            for x in 0..w {
                copy_mass += 4.0 * cell(x, y);
            }
        }
        let mut mass: f32 = self.lenia.a.iter().sum();
        for k in 0..SEEDS {
            if k > 0 && mass + copy_mass > SEED_DENSITY * CELLS {
                break;
            }
            mass += copy_mass;
            let spot = |r: &mut Rng, size: usize| (r.range(0, Q as i32) + N as i32 - size as i32 / 2) as usize;
            let ox = spot(&mut self.rng, w);
            let oy = spot(&mut self.rng, h);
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

    /// One step; `audio` is `None` without live audio.
    pub fn step(&mut self, audio: Option<&Audio>) {
        self.lenia.speed = match audio {
            Some(a) => QUIET_SPEED + (LOUD_SPEED - QUIET_SPEED) * a.level as f32 / 255.0,
            None => 1.0,
        };
        let beat = audio.is_some_and(|a| a.beats != self.beats);
        if let Some(a) = audio {
            self.beats = a.beats;
        }
        let mass = self.lenia.step();
        self.symmetrize();
        self.age += 1;

        let end = if mass < DEAD_MASS {
            End::Dead
        } else if mass > BOOM_DENSITY * CELLS {
            End::Boom
        } else if core::mem::take(&mut self.skip) {
            End::Skipped
        } else if self.waiting > 0 || (self.age.is_multiple_of(CHECK_STEPS) && self.settled(mass)) {
            // Settled: with audio, switch on the next beat (or give up
            // waiting).
            if audio.is_some() && !beat && self.waiting < BEAT_WAIT_STEPS {
                self.waiting += 1;
                return;
            }
            End::Still
        } else if self.age >= SCENE_STEPS {
            End::Done
        } else {
            return;
        };
        self.last_end = Some((end, self.age));
        if self.age < GRACE_STEPS && matches!(end, End::Dead | End::Boom) {
            // A dud start (also when the old world swamped it): retry on a
            // clean world.
            self.begin(self.species, 0.0);
        } else {
            // Release the next species into what is left of this one.
            let s = self.next_species();
            self.begin(s, if end == End::Boom { 0.0 } else { RETAIN });
        }
    }

    /// Whether the world changed less than `STILL_CHANGE` since the last
    /// check (or scene start); updates the reference.
    fn settled(&mut self, mass: f32) -> bool {
        let mut change = 0u32;
        for y in 0..Q {
            for x in 0..Q {
                let v = (self.lenia.a[y * N + x] * 255.0) as u8;
                let r = &mut self.reference[y * Q + x];
                change += v.abs_diff(*r) as u32;
                *r = v;
            }
        }
        // The quadrant holds a quarter of the mass.
        change as f32 / 255.0 < STILL_CHANGE * mass / 4.0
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
        s.hue = SPECIES[self.species].hue;
    }
}

/// Looks up a catalogue creature by code.
pub fn creature(code: &str) -> &'static Creature {
    ZOO.iter().find(|c| c.code == code).expect("unknown creature code")
}
