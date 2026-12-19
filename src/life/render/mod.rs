//! Turns snapshots into colours, blended between the last two steps and
//! mirrored into the four quadrants. Per frame, over the top-left quadrant:
//!
//! 1. the base colour ([`colour`]), of older moments further out
//!    ([`past`]), sampled through the [`swirl`], the radial [`warp`] and
//!    the [`tunnel`];
//! 2. [`sparkle`], then the feedback [`trails`] (which keep what this
//!    stage drew);
//! 3. the spin blur ([`swish`]), the outlines ([`neon`]) and the
//!    square rings ([`chase`]), then the palette ([`super::palette`]);
//! 4. the red/cyan split ([`anaglyph`]), mirrored onto the canvas;
//! 5. on the whole panel, the six-fold [`kaleido`] and the [`symbol`]
//!    glowing through.
//!
//! Each effect runs at the strength [`Mix`] gives (see [`super::effects`]).
//! With live audio, loudness sets the brightness, bass tightens the rings
//! and drives the effects, and each beat jumps the hue and flashes.

mod anaglyph;
mod chase;
mod colour;
mod grid;
mod kaleido;
mod neon;
mod past;
mod sparkle;
mod swirl;
mod swish;
mod symbol;
mod trails;
mod tunnel;
mod warp;

use super::audio::Audio;
use super::canvas::Output;
use super::effects::Mix;
use super::ports::{Canvas, Profile};
use super::{N, Q};
use colour::{
    HUE, HUE_PER_CELL, HUE_PER_DENSITY, HUE_PER_GROWTH, HUE_PER_SPECIES, HUE_PERIOD_MS, hsv,
};
use grid::{CENTRE, fold};
use kaleido::Kaleido;
use past::{Light, Past};
use sparkle::Sparkle;
use swirl::Swirl;
use symbol::Symbol;
use trails::Trails;
use tunnel::Tunnel;
use warp::Warp;

const TAU: f32 = core::f32::consts::TAU;
/// Audio: brightness (of 256) at silence and full loudness; a beat flashes
/// to full and fades over `BEAT_MS` (the effects' echo of it too), and
/// jumps the hue by `HUE_PER_BEAT`. Bass is smoothed by `BASS_SMOOTH` per
/// frame.
const QUIET_GAIN: u32 = 70;
const LOUD_GAIN: u32 = 200;
const BEAT_MS: u64 = 300;
const HUE_PER_BEAT: i32 = HUE / 8;
const BASS_SMOOTH: f32 = 0.3;
/// Without a beat for `OWN_BEAT_AFTER_MS`, the chase steps to its own, every `OWN_BEAT_MS`.
const OWN_BEAT_MS: u64 = 900;
const OWN_BEAT_AFTER_MS: u64 = 2000;
/// Cells from the centre to past the corner.
const RINGS: usize = 47;

/// An 8-bit "intended look" colour (before gamma and bit depth).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Px {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Px {
    pub const BLACK: Px = Px { r: 0, g: 0, b: 0 };
}

/// The brightest channel of `p`.
#[inline(always)]
fn value(p: Px) -> u32 {
    p.r.max(p.g).max(p.b) as u32
}

/// `a` blended toward `b` by `t` (0..=256).
#[inline(always)]
fn lerp(a: Px, b: Px, t: u32) -> Px {
    let ch = |a: u8, b: u8| ((a as u32 * (256 - t) + b as u32 * t) >> 8) as u8;
    Px {
        r: ch(a.r, b.r),
        g: ch(a.g, b.g),
        b: ch(a.b, b.b),
    }
}

/// What the renderer needs from one simulation step.
pub struct Snapshot {
    /// Density A in 0..=65535 over the top-left quadrant.
    pub a: [u16; Q * Q],
    /// Growth G in -127..=127 over the top-left quadrant.
    pub g: [i8; Q * Q],
    /// Species hue offset step.
    pub hue: u8,
}

impl Snapshot {
    pub const EMPTY: Snapshot = Snapshot {
        a: [0; Q * Q],
        g: [0; Q * Q],
        hue: 0,
    };
}

/// Density (0..=255) and growth of each quadrant cell, between steps.
type Field = [(i16, i16); Q * Q];

/// What drives a frame besides the snapshots.
#[derive(Clone, Copy, Debug)]
pub struct Cues {
    /// Clock for the colour drift, beat flashes and effect phases.
    pub now_ms: u64,
    /// Live audio, `None` without.
    pub audio: Option<Audio>,
    /// Effect strengths.
    pub mix: Mix,
}

pub struct Renderer {
    out: Output,
    warp: Warp,
    swirl: Swirl,
    trails: Trails,
    tunnel: Tunnel,
    past: Past,
    /// Beats seen, when the last one came, and the hue jumps so far.
    beats: u32,
    beat_ms: u64,
    beat_hue: i32,
    /// Smoothed bass, 0..=1.
    bass: f32,
    /// The frame being drawn (then kept by the trails), and the finished
    /// one (swished, coloured) before the anaglyph.
    next: [Px; Q * Q],
    shown: [Px; Q * Q],
}

impl Renderer {
    /// All zeros; `start` sets it up, in place.
    pub const EMPTY: Self = Self {
        out: Output::EMPTY,
        warp: Warp::EMPTY,
        swirl: Swirl::EMPTY,
        trails: Trails::EMPTY,
        tunnel: Tunnel::EMPTY,
        past: Past::EMPTY,
        beats: 0,
        beat_ms: 0,
        beat_hue: 0,
        bass: 0.0,
        next: [Px::BLACK; Q * Q],
        shown: [Px::BLACK; Q * Q],
    };

    /// Sets up the tables, for a display with this `profile`.
    pub fn start(&mut self, profile: Profile) {
        self.out.start(profile);
        self.warp.start();
        self.swirl.start();
        self.tunnel.start();
    }

    /// Draws `prev` blended toward `cur` by `t` (0..=256), as `cues` say. In IRAM on the device, like the simulation's hot loops.
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.render"))]
    #[inline(never)]
    pub fn render<C: Canvas>(
        &mut self,
        prev: &Snapshot,
        cur: &Snapshot,
        t: u32,
        cues: &Cues,
        canvas: &mut C,
    ) {
        let (now_ms, audio, mix) = (cues.now_ms, cues.audio.as_ref(), cues.mix);
        let t = t.min(256) as i32;
        let (gain, per_cell) = match audio {
            Some(au) => {
                if au.beats != self.beats {
                    self.beats = au.beats;
                    self.beat_ms = now_ms;
                    self.beat_hue = (self.beat_hue + HUE_PER_BEAT) % HUE;
                }
                let flash =
                    256 - (now_ms.saturating_sub(self.beat_ms) * 256 / BEAT_MS).min(256) as u32;
                let level = QUIET_GAIN + au.level as u32 * (LOUD_GAIN - QUIET_GAIN) / 255;
                let gain = (level + (256 - level) * flash / 256).min(256);
                (gain, HUE_PER_CELL + au.bass as i32 * HUE_PER_CELL / 255)
            }
            None => (256, HUE_PER_CELL),
        };
        // Hue base: drifting with time, offset per species and by beats.
        let hue0 = ((now_ms % HUE_PERIOD_MS) * HUE as u64 / HUE_PERIOD_MS) as i32
            + cur.hue as i32 * HUE_PER_SPECIES
            + self.beat_hue;
        let bass = audio.map_or(0.0, |au| au.bass as f32 / 255.0);
        self.bass += (bass - self.bass) * BASS_SMOOTH;
        // Time since the last beat (with audio), and its echo: 1 on the
        // beat, easing to 0 over `BEAT_MS`.
        let beat_age = audio.map(|_| now_ms.saturating_sub(self.beat_ms));
        let echo = match beat_age {
            Some(age) if age < BEAT_MS => 1.0 - age as f32 / BEAT_MS as f32,
            _ => 0.0,
        };
        let (beat, age) = match beat_age {
            Some(age) if age < OWN_BEAT_AFTER_MS => (self.beats, age),
            _ => ((now_ms / OWN_BEAT_MS) as u32, now_ms % OWN_BEAT_MS),
        };
        self.warp.prepare(mix.warp, self.bass, now_ms, beat_age);
        self.swirl.prepare(mix.swirl, self.bass, now_ms);
        self.trails.prepare(mix.trails, self.bass, now_ms, echo);
        self.tunnel.prepare(mix.tunnel, self.bass, echo, now_ms);
        let sparkle = Sparkle::new(mix.sparkle, now_ms, beat_age);
        // Blended once, sampled four times by the warp.
        let mut field: Field = [(0, 0); Q * Q];
        for (i, f) in field.iter_mut().enumerate() {
            let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
            let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
            *f = (
                ((a0 + (a1 - a0) * t / 256) >> 8) as i16,
                (g0 + (g1 - g0) * t / 256) as i16,
            );
        }
        // The light of this frame, or of earlier ones further out.
        self.past.pass(
            mix.slitscan,
            now_ms,
            (hue0, gain),
            &self.warp.radius,
            &mut field,
        );
        let lights: [Light; RINGS] =
            core::array::from_fn(|r| self.past.light(mix.slitscan, r, (hue0, gain)));
        let cell = |i: usize| (field[i].0 as i32, field[i].1 as i32);
        self.out.next_frame();
        let c = CENTRE;
        for y in 0..Q {
            for x in 0..Q {
                // Sample at the warped radius, along the same ray, of the
                // swirled cell, in 1/256 cells (offset by N so truncation
                // floors).
                let i = y * Q + x;
                let (k, rs) = self.warp.at(i);
                let radius = self.warp.radius[i];
                let (hue, gain) = lights[(radius >> 2) as usize];
                let (wx, wy) = self.swirl.at(x, y);
                let (fx, fy, light) = self
                    .tunnel
                    .at(i, radius, c + (wx - c) * k, c + (wy - c) * k);
                let sx = ((fx + N as f32) * 256.0) as i32;
                let sy = ((fy + N as f32) * 256.0) as i32;
                let (tx, ty) = (sx & 255, sy & 255);
                let (x0, y0) = ((sx >> 8) - N as i32, (sy >> 8) - N as i32);
                let (xa, xb, ya, yb) = (fold(x0), fold(x0 + 1), fold(y0) * Q, fold(y0 + 1) * Q);
                let (c00, c10, c01, c11) =
                    (cell(xa + ya), cell(xb + ya), cell(xa + yb), cell(xb + yb));
                let lerp2 = |v00: i32, v10: i32, v01: i32, v11: i32| {
                    let top = v00 * (256 - tx) + v10 * tx;
                    let bottom = v01 * (256 - tx) + v11 * tx;
                    (top * (256 - ty) + bottom * ty) >> 16
                };
                let d = lerp2(c00.0, c10.0, c01.0, c11.0) as u32;
                let g = lerp2(c00.1, c10.1, c01.1, c11.1);
                // The colour rings follow the warp too.
                let h = hue + d as i32 * HUE_PER_DENSITY + rs * per_cell + g * HUE_PER_GROWTH;
                // Bright quickly, white-hot cores.
                let v = ((d * 3 / 2).min(255) * gain * light) >> 16;
                let s = 255 - d.saturating_sub(200) * 2;
                let px = sparkle.apply(&field, x, y, hsv(h, s, v));
                self.next[i] = self.trails.apply(x, y, px);
            }
        }
        swish::pass(mix.swish, self.bass, echo, now_ms, &self.next, |i, px| {
            self.shown[i] = px
        });
        neon::pass(mix.neon, echo, now_ms, &self.warp.radius, &mut self.shown);
        chase::pass(mix.chase, beat, age, hue0, &mut self.shown);
        for px in self.shown.iter_mut() {
            *px = mix.tint.apply(*px);
        }
        let kaleido = Kaleido::new(mix.kaleido, self.bass, echo, now_ms);
        let symbol = Symbol::new(mix.glyph, mix.symbol, echo, now_ms, hue0);
        anaglyph::pass(
            mix.anaglyph,
            self.bass,
            echo,
            now_ms,
            &self.shown,
            |x, y, left, right| {
                // One colour per half, four mirrored pixels (each dithered at
                // its own position).
                let (mx, my) = (N - 1 - x, N - 1 - y);
                let mut four = [(x, y, left), (mx, y, right), (x, my, left), (mx, my, right)];
                if kaleido.strength > 0 {
                    let (a, b) = (
                        kaleido.at(x, y, &self.shown),
                        kaleido.at(mx, y, &self.shown),
                    );
                    for (p, star) in four.iter_mut().zip([a, b, b, a]) {
                        p.2 = lerp(p.2, star, kaleido.strength);
                    }
                }
                for (px_x, px_y, px) in four {
                    let px = symbol.apply(px_x, px_y, px);
                    canvas.set(px_x as i32, px_y as i32, self.out.map(px_x, px_y, px));
                }
            },
        );
        self.trails.keep(&mut self.next);
    }
}
