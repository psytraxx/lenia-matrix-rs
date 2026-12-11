//! The simulation plus a curator: seeds a species, watches it, and when the
//! world dies, boils over, freezes or simply gets old, fades it out and
//! seeds the next one.

use super::lenia::{Lenia, Stats};
use super::render::Snapshot;
use super::species::SPECIES;
use super::zoo::{Creature, ZOO};
use super::util::Rng;
use super::{N, STEP_HZ};

const CELLS: f32 = (N * N) as f32;
/// Fade in/out duration.
const FADE_STEPS: u32 = STEP_HZ * 2;
/// Below this total mass the world is dead.
const DEAD_MASS: f32 = 2.0;
/// Above this mean density it has boiled over into noise.
const BOOM_DENSITY: f32 = 0.33;
/// Mean |ΔA| per cell below which a step counts as frozen.
const STILL_MOTION: f32 = 2e-5;
/// Frozen this long ends a life.
const STILL_STEPS: u32 = STEP_HZ * 10;
/// Even a healthy world is replaced after this long, for variety.
pub const MAX_AGE: u32 = STEP_HZ * 90;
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
    FadeOut,
}

pub struct World {
    pub lenia: Lenia,
    rng: Rng,
    species: usize,
    phase: Phase,
    /// Steps in the current life.
    age: u32,
    /// Consecutive frozen steps.
    still: u32,
    /// Display fade, 0..=FADE_STEPS.
    fade: u32,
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
        fade: 0,
        last_end: None,
        last_stats: Stats { mass: 0.0, motion: 0.0 },
        pinned: None,
        custom: None,
    };

    /// Starts the first life. Separate from construction so the world can be
    /// built in place in a static.
    pub fn start(&mut self, seed: u32) {
        self.rng = Rng::new(seed);
        let first = self.pinned.unwrap_or(self.rng.range(0, SPECIES.len() as i32) as usize);
        self.begin(first);
    }

    pub fn species(&self) -> usize {
        self.species
    }

    fn begin(&mut self, species: usize) {
        self.species = species;
        let (creature, copies) = match self.custom {
            Some(c) => (&ZOO[c], 1),
            None => (creature(SPECIES[species].code), SPECIES[species].copies),
        };
        self.lenia.configure(creature.params);
        self.release(creature, copies);
        self.phase = Phase::FadeIn;
        self.age = 0;
        self.still = 0;
    }

    /// Places `copies` of the creature at random spots, each randomly
    /// rotated or mirrored.
    fn release(&mut self, c: &Creature, copies: u8) {
        let a = &mut self.lenia.a;
        a.fill(0.0);
        let (w, h) = (c.w as usize, c.h as usize);
        let copies = copies.max(1) as usize;
        let (x0, y0) = (self.rng.range(0, N as i32) as usize, self.rng.range(0, N as i32) as usize);
        for k in 0..copies {
            // Spread evenly over the torus (copies that touch fuse and boil
            // over): 2 sit diagonally opposite, 3 on a skewed lattice.
            let skew = if copies == 3 { 2 } else { 1 };
            let ox = x0 + k * N / copies;
            let oy = y0 + (k * skew * N / copies) % N;
            let o = self.rng.next_u32();
            for y in 0..h {
                for x in 0..w {
                    let v = c.cells[y * w + x];
                    if v == 0 {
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
                    a[i] = (a[i] + v as f32 / 255.0).min(1.0);
                }
            }
        }
    }

    fn next_species(&mut self) -> usize {
        if let Some(p) = self.pinned {
            return p;
        }
        if SPECIES.len() < 2 {
            return 0;
        }
        // Any species but the current one.
        let k = self.rng.range(1, SPECIES.len() as i32) as usize;
        (self.species + k) % SPECIES.len()
    }

    pub fn step(&mut self) {
        let st = self.lenia.step();
        self.last_stats = st;
        self.age += 1;

        let end = if st.mass < DEAD_MASS {
            Some(End::Dead)
        } else if st.mass > BOOM_DENSITY * CELLS {
            Some(End::Boom)
        } else if self.still >= STILL_STEPS {
            Some(End::Still)
        } else if self.age >= MAX_AGE {
            Some(End::Old)
        } else {
            None
        };
        if st.motion < STILL_MOTION * CELLS {
            self.still += 1;
        } else {
            self.still = 0;
        }

        match self.phase {
            Phase::FadeIn | Phase::Alive => {
                if let Some(e) = end {
                    self.last_end = Some((e, self.age));
                    if self.age < GRACE_STEPS && matches!(e, End::Dead | End::Boom) {
                        // A dud seed: retry quietly, without a visible fade.
                        self.begin(self.species);
                        if self.fade >= FADE_STEPS {
                            self.phase = Phase::Alive;
                        }
                    } else {
                        self.phase = Phase::FadeOut;
                    }
                } else if self.phase == Phase::FadeIn {
                    self.fade += 1;
                    if self.fade >= FADE_STEPS {
                        self.phase = Phase::Alive;
                    }
                }
            }
            Phase::FadeOut => {
                self.fade = self.fade.saturating_sub(1);
                if self.fade == 0 {
                    let s = self.next_species();
                    self.begin(s);
                }
            }
        }
    }

    /// Writes what the renderer needs.
    pub fn snapshot(&self, s: &mut Snapshot) {
        for i in 0..N * N {
            s.a[i] = (self.lenia.a[i] * 65535.0) as u16;
            s.g[i] = (self.lenia.growth(i) * 127.0) as i8;
        }
        s.level = (self.fade.min(FADE_STEPS) * 255 / FADE_STEPS) as u8;
        s.palette = SPECIES[self.species].palette;
    }
}

/// Looks up a catalogue creature by code.
pub fn creature(code: &str) -> &'static Creature {
    ZOO.iter().find(|c| c.code == code).expect("unknown creature code")
}
