//! Turns snapshots into colours: full-saturation hue from time, density,
//! distance from the centre and growth, blended between the last two steps
//! and mirrored into the four quadrants. Then the effects, each at the
//! strength [`Mix`] gives (see [`super::effects`]): a swirl about each
//! quadrant's centre, a radial warp (breathing lens, outward ripples, beat
//! shockwaves), sparkle, feedback trails and a spin blur (swish); then the
//! palette ([`super::palette`]), and last a red/cyan split (anaglyph). With
//! live audio, loudness sets the brightness, bass tightens the rings and
//! drives the effects, and each beat jumps the hue and flashes.

use super::audio::Audio;
use super::canvas::Output;
use super::effects::Mix;
use super::ports::{Canvas, Profile};
use super::util::{cos, hash, sin, sqrt};
use super::{N, Q};

/// One full trip around the colour wheel.
const HUE_PERIOD_MS: u64 = 12_000;
/// Hue units: 6 sectors of 256.
const HUE: i32 = 6 * 256;
/// Hue gained per density level (0..=255): contour bands across a creature.
const HUE_PER_DENSITY: i32 = 3;
/// Hue gained per cell of distance from the centre: concentric rings.
const HUE_PER_CELL: i32 = 28;
/// Hue swing from growth (-127..=127): growing fronts vs decaying tails.
const HUE_PER_GROWTH: i32 = 2;
/// Hue offset between species (by `Species::hue`).
const HUE_PER_SPECIES: i32 = 300;
/// Warp: the picture breathes (zooms by up to `LENS`, one cycle per
/// `LENS_MS`) and ripples outward (`RIPPLE` cells deep, a wave every
/// `RIPPLE_LENGTH` cells, one wave per `RIPPLE_MS`). Both depend only on the
/// distance from the centre, so the kaleidoscope symmetry holds.
const LENS: f32 = 0.12;
const LENS_MS: u64 = 4000;
const RIPPLE: f32 = 1.5;
const RIPPLE_LENGTH: f32 = 12.0;
const RIPPLE_MS: u64 = 1500;
const TAU: f32 = core::f32::consts::TAU;
/// Audio warp: bass zooms in by up to `BASS_ZOOM` and deepens the
/// breathing by up to `1 + BASS_LENS` times (smoothed by `BASS_SMOOTH` per
/// frame); each beat sends a bulge `BEAT_PUSH` cells deep and
/// `BEAT_WAVE_WIDTH` cells wide out from the centre, crossing the panel in
/// `BEAT_WAVE_MS` while it fades.
const BASS_ZOOM: f32 = 0.15;
const BASS_LENS: f32 = 2.0;
const BASS_SMOOTH: f32 = 0.3;
const BEAT_PUSH: f32 = 3.0;
const BEAT_WAVE_WIDTH: f32 = 5.0;
const BEAT_WAVE_MS: u64 = 600;
/// Swirl, in quadrant coordinates (so the mirrors make four vortices,
/// turning alternately): cells twist about the quadrant's centre by up to
/// `SWIRL` radians, fading out at `SWIRL_RADIUS` cells, swinging back and
/// forth once per `SWIRL_MS`; bass twists up to `1 + BASS_SWIRL` times
/// harder.
const SWIRL: f32 = 1.2;
const SWIRL_RADIUS: f32 = 18.0;
const SWIRL_MS: u64 = 6000;
const BASS_SWIRL: f32 = 1.0;
/// Swirl table size: > (quadrant centre to corner) · RSTEPS.
const QTABLE: usize = 92;
/// Centre to corner, in cells.
const REACH: f32 = core::f32::consts::FRAC_1_SQRT_2 * N as f32;
/// Feedback: the previous frame, zoomed outward by `TRAIL_ZOOM` per second
/// and faded with time constant `TRAIL_MS`, stays wherever it is brighter
/// than the new picture: glowing afterimages that stream out of the centre.
const TRAIL_ZOOM: f32 = 0.25;
const TRAIL_MS: f32 = 400.0;
/// Audio feedback: bass speeds the outward stream up to `1 + BASS_TRAIL`
/// times; a beat makes trails last up to `1 + BEAT_TRAIL` times longer,
/// easing back over `BEAT_MS`.
const BASS_TRAIL: f32 = 3.0;
const BEAT_TRAIL: f32 = 2.0;
/// Sparkle: lit cells (density over `SPARKLE_MIN`) twinkle as small stars
/// (the cell, and its four neighbours at `1/SPARKLE_ARM`), each flaring and
/// fading over `TWINKLE_MS`; a cell starts one with a chance of
/// `SPARKLE_RATE` in 256 per twinkle, up to `SPARKLE_BEAT` more right after
/// a beat (easing back over `SPARKLE_BEAT_MS`). Drawn before the trails
/// are stored, so with trails they stream out like comets.
const TWINKLE_MS: u32 = 600;
const SPARKLE_RATE: u32 = 10;
const SPARKLE_BEAT: u32 = 64;
const SPARKLE_BEAT_MS: u64 = 600;
const SPARKLE_MIN: i16 = 24;
const SPARKLE_ARM: u32 = 3;
/// Swish: copies of the picture turned about the centre by up to ±`SWISH`
/// radians (`SWISH_TAPS` turns each way), each fainter the further it is
/// turned, stay wherever they are brighter: light streaks along circles.
/// Bass widens them up to `1 + BASS_SWISH` times, and each beat whooshes
/// them up to `BEAT_SWISH` radians further, easing back over `BEAT_MS`.
const SWISH: f32 = 0.08;
const BASS_SWISH: f32 = 1.0;
const BEAT_SWISH: f32 = 0.2;
const SWISH_TAPS: usize = 3;
/// Anaglyph: the red channel comes from the picture shifted `SPLIT` cells
/// one way, green and blue from it shifted the other way (red/cyan double
/// vision, overlaps keep their colour), bass and beats pulling up to
/// `BASS_SPLIT` and `BEAT_SPLIT` cells further apart.
const SPLIT: f32 = 1.0;
const BASS_SPLIT: f32 = 1.0;
const BEAT_SPLIT: f32 = 1.5;
/// The warp is tabulated per frame over the radius in steps of 1/`RSTEPS`
/// cell (float sqrt, sin and division are software on the S3).
const RSTEPS: f32 = 4.0;
const RTABLE: usize = 184; // > (centre to corner) · RSTEPS

/// Audio: brightness (of 256) at silence and full loudness; a beat flashes
/// to full and fades over `BEAT_MS`, and jumps the hue by `HUE_PER_BEAT`.
const QUIET_GAIN: u32 = 70;
const LOUD_GAIN: u32 = 200;
const BEAT_MS: u64 = 300;
const HUE_PER_BEAT: i32 = HUE / 8;

/// Full-saturation-ish HSV to RGB: `h` in 0..HUE, `s` and `v` in 0..=255.
fn hsv(h: i32, s: u32, v: u32) -> Px {
    let h = h.rem_euclid(HUE) as u32;
    let (sector, f) = (h >> 8, h & 255);
    let p = v * (255 - s) / 255;
    let q = v * (255 - s * f / 255) / 255;
    let t = v * (255 - s * (255 - f) / 255) / 255;
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Px { r: r as u8, g: g as u8, b: b as u8 }
}

/// An 8-bit "intended look" colour (before gamma and bit depth).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Px {
    pub r: u8,
    pub g: u8,
    pub b: u8,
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
    pub const EMPTY: Snapshot =
        Snapshot { a: [0; Q * Q], g: [0; Q * Q], hue: 0 };
}

/// `buf` (a quadrant) at panel position (`sx`, `sy`) in 1/256 cells, offset
/// by `N` cells so truncation floors (see `fixed`), bilinear, mirrored and
/// wrapped like the world.
#[inline(always)]
fn sample(buf: &[Px; Q * Q], sx: i32, sy: i32) -> (u32, u32, u32) {
    let (tx, ty) = ((sx & 255) as u32, (sy & 255) as u32);
    let (x0, y0) = ((sx >> 8) - N as i32, (sy >> 8) - N as i32);
    let (xa, xb, ya, yb) = (fold(x0), fold(x0 + 1), fold(y0) * Q, fold(y0 + 1) * Q);
    let (p00, p10, p01, p11) = (buf[xa + ya], buf[xb + ya], buf[xa + yb], buf[xb + yb]);
    let ch = |get: fn(&Px) -> u8| {
        let top = get(&p00) as u32 * (256 - tx) + get(&p10) as u32 * tx;
        let bottom = get(&p01) as u32 * (256 - tx) + get(&p11) as u32 * tx;
        (top * (256 - ty) + bottom * ty) >> 16
    };
    (ch(|p| p.r), ch(|p| p.g), ch(|p| p.b))
}

/// `buf` at (`sx`, `sy`) like `sample`, but the nearest cell: a quarter of
/// the work, for the faded swish taps where blending doesn't show.
#[inline(always)]
fn nearest(buf: &[Px; Q * Q], sx: i32, sy: i32) -> Px {
    buf[fold(((sy + 128) >> 8) - N as i32) * Q + fold(((sx + 128) >> 8) - N as i32)]
}

/// A panel coordinate in `sample`'s units, times `scale` (256 or 65536).
fn fixed(v: f32, scale: f32) -> i32 {
    ((v + N as f32) * scale) as i32
}

/// Folds a panel coordinate (any integer) into the top-left quadrant: the
/// world wraps around (a torus) and mirrors at both centre lines.
#[inline(always)]
fn fold(v: i32) -> usize {
    // N is a power of two: masking is the Euclidean remainder.
    let v = (v & (N as i32 - 1)) as usize;
    if v >= Q { N - 1 - v } else { v }
}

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
    /// Distance of each quadrant cell from the panel centre, in 1/`RSTEPS`
    /// cells.
    radius: [u8; Q * Q],
    /// Distance of each quadrant cell from the quadrant's centre, in
    /// 1/`RSTEPS` cells.
    qradius: [u8; Q * Q],
    /// Beats seen, when the last one came, and the hue jumps so far.
    beats: u32,
    beat_ms: u64,
    beat_hue: i32,
    /// Smoothed bass, 0..=1.
    bass: f32,
    /// The last frame's colours over the quadrant (feedback), the buffer
    /// the next frame is written to, and when the last frame was drawn.
    trail: [Px; Q * Q],
    next: [Px; Q * Q],
    /// The finished frame (swished, coloured), before the anaglyph.
    shown: [Px; Q * Q],
    last_ms: u64,
}

impl Renderer {
    pub fn new(profile: Profile) -> Self {
        let mut radius = [0u8; Q * Q];
        for (i, r) in radius.iter_mut().enumerate() {
            let c = (N as f32 - 1.0) / 2.0;
            let (dx, dy) = ((i % Q) as f32 - c, (i / Q) as f32 - c);
            *r = (sqrt(dx * dx + dy * dy) * RSTEPS + 0.5) as u8;
        }
        let mut qradius = [0u8; Q * Q];
        for (i, r) in qradius.iter_mut().enumerate() {
            let c = (Q as f32 - 1.0) / 2.0;
            let (dx, dy) = ((i % Q) as f32 - c, (i / Q) as f32 - c);
            *r = (sqrt(dx * dx + dy * dy) * RSTEPS + 0.5) as u8;
        }
        Self { out: Output::new(profile), radius, qradius, beats: 0, beat_ms: 0, beat_hue: 0,
            bass: 0.0,
            trail: [Px { r: 0, g: 0, b: 0 }; Q * Q],
            next: [Px { r: 0, g: 0, b: 0 }; Q * Q],
            shown: [Px { r: 0, g: 0, b: 0 }; Q * Q],
            last_ms: 0,
        }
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
                let flash = 256 - (now_ms.saturating_sub(self.beat_ms) * 256 / BEAT_MS).min(256) as u32;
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
        // Warp phases, reduced in integer ms so they stay precise.
        let bass = audio.map_or(0.0, |au| au.bass as f32 / 255.0);
        self.bass += (bass - self.bass) * BASS_SMOOTH;
        let lens = mix.warp
            * (LENS * (1.0 + BASS_LENS * self.bass) * sin(TAU * (now_ms % LENS_MS) as f32 / LENS_MS as f32)
                + BASS_ZOOM * self.bass);
        // The beat's shockwave: where its front is, and how deep it still is.
        let age = now_ms.saturating_sub(self.beat_ms);
        let (front, push) = if audio.is_some() && age < BEAT_WAVE_MS {
            let f = age as f32 / BEAT_WAVE_MS as f32;
            (f * (REACH + BEAT_WAVE_WIDTH), mix.warp * BEAT_PUSH * (1.0 - f))
        } else {
            (0.0, 0.0)
        };
        let phase = TAU * (now_ms % RIPPLE_MS) as f32 / RIPPLE_MS as f32;
        // Swirl angle by distance from the quadrant centre, as (cos, sin).
        let twist = mix.swirl
            * SWIRL
            * (1.0 + BASS_SWIRL * self.bass)
            * sin(TAU * (now_ms % SWIRL_MS) as f32 / SWIRL_MS as f32);
        let mut swirl = [(1.0f32, 0.0f32); QTABLE];
        for (j, s) in swirl.iter_mut().enumerate() {
            let f = (1.0 - j as f32 / RSTEPS / SWIRL_RADIUS).max(0.0);
            let a = twist * f * f;
            *s = (cos(a), sin(a));
        }
        // Per radius: the factor to scale a cell's offset from the centre by,
        // and the warped radius in whole cells (for the colour rings).
        let mut warp = [(1.0f32, 0i32); RTABLE];
        for (j, w) in warp.iter_mut().enumerate().skip(1) {
            let r = j as f32 / RSTEPS;
            let mut rs = r * (1.0 - lens) - mix.warp * RIPPLE * sin(TAU * r / RIPPLE_LENGTH - phase);
            let d = (r - front) / BEAT_WAVE_WIDTH;
            if d.abs() < 1.0 {
                // Smooth bump: sampling nearer the centre pushes the
                // picture outward.
                let b = 1.0 - d * d;
                rs -= push * b * b;
            }
            *w = (rs / r, rs as i32);
        }
        // Density (0..=255) and growth of each quadrant cell, between steps:
        // blended once, sampled four times by the warp.
        let mut field = [(0i16, 0i16); Q * Q];
        for (i, f) in field.iter_mut().enumerate() {
            let (a0, a1) = (prev.a[i] as i32, cur.a[i] as i32);
            let (g0, g1) = (prev.g[i] as i32, cur.g[i] as i32);
            *f = (((a0 + (a1 - a0) * t / 256) >> 8) as i16, (g0 + (g1 - g0) * t / 256) as i16);
        }
        let cell = |i: usize| (field[i].0 as i32, field[i].1 as i32);
        // Feedback zoom and fade for the time since the last frame.
        let dt = now_ms.saturating_sub(self.last_ms).min(100) as f32;
        self.last_ms = now_ms;
        let zoom = 1.0 - TRAIL_ZOOM * (1.0 + BASS_TRAIL * self.bass) * dt / 1000.0;
        let echo = if audio.is_some() && age < BEAT_MS { 1.0 - age as f32 / BEAT_MS as f32 } else { 0.0 };
        let trail_ms = TRAIL_MS * (1.0 + BEAT_TRAIL * echo);
        let fade = (256.0 * mix.trails * (1.0 - dt / trail_ms)).max(0.0) as u32;
        let sparkle = (256.0 * mix.sparkle) as u32;
        let sparkle_rate = SPARKLE_RATE
            + if audio.is_some() && age < SPARKLE_BEAT_MS {
                SPARKLE_BEAT * (SPARKLE_BEAT_MS - age) as u32 / SPARKLE_BEAT_MS as u32
            } else {
                0
            };
        // Each lit cell twinkles on its own clock; whether it does this
        // time is a hash of the cell and the twinkle. Brightness 0..=255.
        let twinkle = |x: usize, y: usize| -> u32 {
            let i = y * Q + x;
            if field[i].0 <= SPARKLE_MIN {
                return 0;
            }
            let i = i as u32;
            let tt = (now_ms as u32).wrapping_add(hash(i) % TWINKLE_MS);
            if hash(i ^ (tt / TWINKLE_MS).wrapping_mul(0x9e37_79b9)) & 255 >= sparkle_rate {
                return 0;
            }
            let b = 255 - ((tt % TWINKLE_MS) * 510 / TWINKLE_MS).abs_diff(255);
            (b * b) >> 8
        };
        self.out.next_frame();
        let c = (N as f32 - 1.0) / 2.0;
        let cq = (Q as f32 - 1.0) / 2.0;
        for y in 0..Q {
            for x in 0..Q {
                // Sample at the warped radius, along the same ray, in
                // 1/256 cells (offset by N so truncation floors).
                let (k, rs) = warp[self.radius[y * Q + x] as usize];
                // Swirled about the quadrant centre first.
                let (cs, sn) = swirl[self.qradius[y * Q + x] as usize];
                let (qx, qy) = (x as f32 - cq, y as f32 - cq);
                let (wx, wy) = (cq + qx * cs - qy * sn, cq + qx * sn + qy * cs);
                let sx = ((c + (wx - c) * k + N as f32) * 256.0) as i32;
                let sy = ((c + (wy - c) * k + N as f32) * 256.0) as i32;
                let (tx, ty) = (sx & 255, sy & 255);
                let (x0, y0) = ((sx >> 8) - N as i32, (sy >> 8) - N as i32);
                let (xa, xb, ya, yb) = (fold(x0), fold(x0 + 1), fold(y0) * Q, fold(y0 + 1) * Q);
                let (c00, c10, c01, c11) = (cell(xa + ya), cell(xb + ya), cell(xa + yb), cell(xb + yb));
                let lerp2 = |v00: i32, v10: i32, v01: i32, v11: i32| {
                    let top = v00 * (256 - tx) + v10 * tx;
                    let bottom = v01 * (256 - tx) + v11 * tx;
                    (top * (256 - ty) + bottom * ty) >> 16
                };
                let d = lerp2(c00.0, c10.0, c01.0, c11.0) as u32;
                let g = lerp2(c00.1, c10.1, c01.1, c11.1);
                // The colour rings follow the warp too.
                let h = hue0 + d as i32 * HUE_PER_DENSITY + rs * per_cell + g * HUE_PER_GROWTH;
                // Bright quickly, white-hot cores.
                let v = ((d * 3 / 2).min(255) * gain) >> 8;
                let s = 255 - d.saturating_sub(200) * 2;
                let mut px = hsv(h, s, v);
                if sparkle > 0 {
                    let (l, r, u, dn) = (fold(x as i32 - 1), fold(x as i32 + 1), fold(y as i32 - 1), fold(y as i32 + 1));
                    let arms = twinkle(l, y).max(twinkle(r, y)).max(twinkle(x, u)).max(twinkle(x, dn));
                    let b = twinkle(x, y).max(arms / SPARKLE_ARM);
                    let w = ((b * sparkle) >> 8) as u8;
                    px = Px { r: px.r.max(w), g: px.g.max(w), b: px.b.max(w) };
                }
                // Feedback: the last frame, sampled nearer the centre (so it
                // streams outward), faded, wherever it is brighter.
                let fx = ((c + (x as f32 - c) * zoom) * 256.0) as i32;
                let fy = ((c + (y as f32 - c) * zoom) * 256.0) as i32;
                let (tx, ty) = (fx & 255, fy & 255);
                let (xa, ya) = ((fx >> 8) as usize, (fy >> 8) as usize);
                let (xb, yb) = (fold(xa as i32 + 1), fold(ya as i32 + 1) * Q);
                let ya = ya * Q;
                let tr = &self.trail;
                let (p00, p10, p01, p11) = (tr[xa + ya], tr[xb + ya], tr[xa + yb], tr[xb + yb]);
                let ch = |f: fn(&Px) -> u8| {
                    let top = f(&p00) as u32 * (256 - tx) as u32 + f(&p10) as u32 * tx as u32;
                    let bottom = f(&p01) as u32 * (256 - tx) as u32 + f(&p11) as u32 * tx as u32;
                    ((((top * (256 - ty) as u32 + bottom * ty as u32) >> 16) * fade) >> 8) as u8
                };
                px = Px {
                    r: px.r.max(ch(|p| p.r)),
                    g: px.g.max(ch(|p| p.g)),
                    b: px.b.max(ch(|p| p.b)),
                };
                self.next[y * Q + x] = px;
            }
        }
        // Swish: the picture turned about the centre a little each way,
        // fading with the turn (cos, sin, weight of 256).
        let swish = mix.swish * (SWISH * (1.0 + BASS_SWISH * self.bass) + BEAT_SWISH * echo);
        let mut turns = [(1.0f32, 0.0f32, 0u32); 2 * SWISH_TAPS];
        for (k, turn) in turns.iter_mut().enumerate() {
            let tap = k / 2 + 1;
            let a = swish * tap as f32 / SWISH_TAPS as f32 * if k % 2 == 0 { 1.0 } else { -1.0 };
            *turn = (cos(a), sin(a), (256 * (SWISH_TAPS + 1 - tap) / (SWISH_TAPS + 1)) as u32);
        }
        for y in 0..Q {
            let row = y * Q;
            if swish > 0.0 {
                // Turned coordinates are linear along a row: start and step
                // per turn, in 1/65536 cells so 32 steps don't drift.
                let dy = y as f32 - c;
                let mut at = [(0i32, 0i32, 0i32, 0i32); 2 * SWISH_TAPS];
                for (a, &(cs, sn, _)) in at.iter_mut().zip(&turns) {
                    let (u, v) = (c - c * cs - dy * sn, c - c * sn + dy * cs);
                    *a = (fixed(u, 65536.0), fixed(v, 65536.0), (cs * 65536.0) as i32, (sn * 65536.0) as i32);
                }
                for x in 0..Q {
                    let mut p = self.next[row + x];
                    for (a, &(_, _, w)) in at.iter_mut().zip(&turns) {
                        let q = nearest(&self.next, a.0 >> 8, a.1 >> 8);
                        (a.0, a.1) = (a.0 + a.2, a.1 + a.3);
                        let f = |v: u8| ((v as u32 * w) >> 8) as u8;
                        p = Px { r: p.r.max(f(q.r)), g: p.g.max(f(q.g)), b: p.b.max(f(q.b)) };
                    }
                    self.shown[row + x] = mix.tint.apply(p);
                }
            } else {
                for x in 0..Q {
                    self.shown[row + x] = mix.tint.apply(self.next[row + x]);
                }
            }
        }
        // Anaglyph: red from one side, cyan from the other. The right half
        // is the left mirrored, so it takes them the other way round and
        // the whole picture splits the same way.
        let split = mix.anaglyph * (SPLIT + BASS_SPLIT * self.bass + BEAT_SPLIT * echo);
        let shift = (split * 256.0) as i32;
        for y in 0..Q {
            for x in 0..Q {
                let i = y * Q + x;
                let (left, right) = if split > 0.0 {
                    let (sx, sy) = (fixed(x as f32, 256.0), fixed(y as f32, 256.0));
                    let a = sample(&self.shown, sx + shift, sy);
                    let b = sample(&self.shown, sx - shift, sy);
                    let px = |red: (u32, u32, u32), cyan: (u32, u32, u32)| Px {
                        r: red.0 as u8,
                        g: cyan.1 as u8,
                        b: cyan.2 as u8,
                    };
                    (px(a, b), px(b, a))
                } else {
                    (self.shown[i], self.shown[i])
                };
                // One colour per half, four mirrored pixels (each dithered
                // at its own position).
                let (mx, my) = (N - 1 - x, N - 1 - y);
                for (px_x, px_y, px) in [(x, y, left), (mx, y, right), (x, my, left), (mx, my, right)] {
                    canvas.set(px_x as i32, px_y as i32, self.out.map(px_x, px_y, px));
                }
            }
        }
        core::mem::swap(&mut self.trail, &mut self.next);
    }
}
