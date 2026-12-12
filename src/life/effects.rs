//! Which visual effects and palette run, and how strongly: the policy, kept
//! apart from the renderer. The renderer always runs the same pipeline (swirl,
//! radial warp, feedback trails, swish, anaglyph) and only takes a strength
//! per effect from 0 (identity) to 1; switching effects is moving those
//! strengths, which glide over `FADE_MS`, so changes morph instead of
//! cutting.

use super::palette::{PALETTES, Palette, Tint};
use super::util::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Each quadrant twists about its own centre (four mirrored vortices).
    Swirl,
    /// Breathing lens, outward ripples, beat shockwaves.
    Warp,
    /// Glowing afterimages streaming out of the centre.
    Trails,
    /// Spin blur: the picture smeared along circles about the centre.
    Swish,
    /// Double vision: red and cyan copies pulled apart sideways, like
    /// 3D glasses.
    Anaglyph,
}

/// Every effect, for fading each toward its target.
const EFFECTS: [Effect; 5] = [Effect::Swirl, Effect::Warp, Effect::Trails, Effect::Swish, Effect::Anaglyph];

/// The combinations the director picks from: none (the plain picture) up to
/// two effects.
pub const COMBOS: &[&[Effect]] = &[
    &[Effect::Warp],
    &[Effect::Swirl],
    &[Effect::Trails],
    &[Effect::Warp, Effect::Trails],
    &[Effect::Swirl, Effect::Warp],
    &[Effect::Swirl, Effect::Trails],
    &[],
    &[Effect::Swish],
    &[Effect::Anaglyph],
    &[Effect::Swirl, Effect::Swish],
    &[Effect::Warp, Effect::Anaglyph],
];
/// How long a combination stays.
pub const SWITCH_MS: u64 = 30_000;
/// How often sparkle is switched on or off by a coin toss, on its own, over
/// whatever effects and palette run.
pub const SPARKLE_MS: u64 = 15_000;
/// How long a palette stays (out of step with the effects, so the two
/// layers recombine).
pub const PALETTE_MS: u64 = 20_000;
/// How long an effect takes to fade fully in or out, and a palette to
/// fade into the next.
const FADE_MS: f32 = 2000.0;

/// Effect strengths, 0 (off) to 1, and the palette, as the renderer takes
/// them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub swirl: f32,
    pub warp: f32,
    pub trails: f32,
    pub swish: f32,
    pub anaglyph: f32,
    pub sparkle: f32,
    pub tint: Tint,
}

/// What the director has picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub effects: &'static [Effect],
    pub palette: Palette,
    pub sparkle: bool,
}

impl Mix {
    fn get_mut(&mut self, e: Effect) -> &mut f32 {
        match e {
            Effect::Swirl => &mut self.swirl,
            Effect::Warp => &mut self.warp,
            Effect::Trails => &mut self.trails,
            Effect::Swish => &mut self.swish,
            Effect::Anaglyph => &mut self.anaglyph,
        }
    }
}

/// Picks a random combination every `SWITCH_MS` and a random palette every
/// `PALETTE_MS` (never the same twice in a row), tosses sparkle on or off
/// every `SPARKLE_MS`, and fades toward them.
pub struct Director {
    rng: Rng,
    combo: usize,
    mix: Mix,
    next_ms: u64,
    last_ms: u64,
    palette: usize,
    palette_next_ms: u64,
    palette_since_ms: u64,
    sparkle: bool,
    sparkle_next_ms: u64,
}

impl Director {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let combo = rng.range(0, COMBOS.len() as i32) as usize;
        let palette = rng.range(0, PALETTES.len() as i32) as usize;
        let tint = Tint { from: PALETTES[palette], to: PALETTES[palette], t: 256 };
        let sparkle = rng.next_u32() & 1 == 1;
        Self {
            rng,
            combo,
            mix: Mix { tint, sparkle: if sparkle { 1.0 } else { 0.0 }, ..Mix::default() },
            next_ms: 0,
            last_ms: 0,
            palette,
            palette_next_ms: 0,
            palette_since_ms: 0,
            sparkle,
            sparkle_next_ms: 0,
        }
    }

    /// The current combination.
    pub fn combo(&self) -> &'static [Effect] {
        COMBOS[self.combo]
    }

    /// The current effects and palette.
    pub fn look(&self) -> Look {
        Look { effects: self.combo(), palette: PALETTES[self.palette], sparkle: self.sparkle }
    }

    /// Advances to `now_ms`; returns the strengths to render with.
    pub fn update(&mut self, now_ms: u64) -> Mix {
        if self.next_ms == 0 {
            self.next_ms = now_ms + SWITCH_MS;
        } else if now_ms >= self.next_ms {
            let k = self.rng.range(1, COMBOS.len() as i32) as usize;
            self.combo = (self.combo + k) % COMBOS.len();
            self.next_ms = now_ms + SWITCH_MS;
        }
        let step = now_ms.saturating_sub(self.last_ms).min(100) as f32 / FADE_MS;
        self.last_ms = now_ms;
        for e in EFFECTS {
            let target = if self.combo().contains(&e) { 1.0 } else { 0.0 };
            let s = self.mix.get_mut(e);
            *s = if *s < target { (*s + step).min(target) } else { (*s - step).max(target) };
        }
        if self.sparkle_next_ms == 0 {
            self.sparkle_next_ms = now_ms + SPARKLE_MS;
        } else if now_ms >= self.sparkle_next_ms {
            self.sparkle = self.rng.next_u32() & 1 == 1;
            self.sparkle_next_ms = now_ms + SPARKLE_MS;
        }
        let target = if self.sparkle { 1.0 } else { 0.0 };
        let s = &mut self.mix.sparkle;
        *s = if *s < target { (*s + step).min(target) } else { (*s - step).max(target) };
        if self.palette_next_ms == 0 {
            self.palette_next_ms = now_ms + PALETTE_MS;
        } else if now_ms >= self.palette_next_ms {
            // Fades on from wherever the last fade got to.
            let from = if self.mix.tint.t >= 128 { self.mix.tint.to } else { self.mix.tint.from };
            let k = self.rng.range(1, PALETTES.len() as i32) as usize;
            self.palette = (self.palette + k) % PALETTES.len();
            self.mix.tint = Tint { from, to: PALETTES[self.palette], t: 0 };
            self.palette_since_ms = now_ms;
            self.palette_next_ms = now_ms + PALETTE_MS;
        }
        if self.mix.tint.t < 256 {
            self.mix.tint.t = ((now_ms - self.palette_since_ms) as f32 * 256.0 / FADE_MS).min(256.0) as u32;
        }
        self.mix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_and_fades() {
        assert!(COMBOS.iter().all(|c| c.len() <= 2));
        let mut d = Director::new(1);
        let first = d.combo();
        // Fades in over FADE_MS, in 20 ms frames.
        let mut m = Mix::default();
        for t in (20..=2500).step_by(20) {
            m = d.update(t);
        }
        let on = |m: &Mix, e: Effect| match e {
            Effect::Swirl => m.swirl,
            Effect::Warp => m.warp,
            Effect::Trails => m.trails,
            Effect::Swish => m.swish,
            Effect::Anaglyph => m.anaglyph,
        };
        for e in EFFECTS {
            assert_eq!(on(&m, e), if first.contains(&e) { 1.0 } else { 0.0 });
        }
        // A different combination after SWITCH_MS.
        for t in (2520..=SWITCH_MS + 3000).step_by(20) {
            m = d.update(t);
        }
        assert_ne!(d.combo(), first);
        for e in EFFECTS {
            assert_eq!(on(&m, e), if d.combo().contains(&e) { 1.0 } else { 0.0 });
        }
    }

    #[test]
    fn sparkle_comes_and_goes() {
        let mut d = Director::new(3);
        let (mut on, mut off) = (false, false);
        for t in (20..=SPARKLE_MS * 20).step_by(20) {
            let m = d.update(t);
            assert!((0.0..=1.0).contains(&m.sparkle));
            on |= m.sparkle == 1.0;
            off |= m.sparkle == 0.0;
        }
        assert!(on && off);
    }

    #[test]
    fn palettes_cycle_and_fade() {
        let mut d = Director::new(7);
        let first = d.look().palette;
        assert_eq!(d.update(20).tint, Tint { from: first, to: first, t: 256 });
        for t in (40..=PALETTE_MS + 1000).step_by(20) {
            d.update(t);
        }
        let mid = d.update(PALETTE_MS + 1020).tint;
        assert_eq!((mid.from, mid.to), (first, d.look().palette));
        assert_ne!(mid.to, first);
        assert!(mid.t > 0 && mid.t < 256);
        for t in (PALETTE_MS + 1040..=PALETTE_MS + 3000).step_by(20) {
            d.update(t);
        }
        assert_eq!(d.update(PALETTE_MS + 3020).tint.t, 256);
    }
}
