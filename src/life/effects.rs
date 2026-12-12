//! Which visual effects run, and how strongly: the policy, kept apart from
//! the renderer. The renderer always runs the same pipeline (swirl, radial
//! warp, feedback trails) and only takes a strength per effect from 0
//! (identity) to 1; switching effects is moving those strengths, which
//! glide over `FADE_MS`, so changes morph instead of cutting.

use super::util::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Each quadrant twists about its own centre (four mirrored vortices).
    Swirl,
    /// Breathing lens, outward ripples, beat shockwaves.
    Warp,
    /// Glowing afterimages streaming out of the centre.
    Trails,
}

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
];
/// How long a combination stays.
pub const SWITCH_MS: u64 = 30_000;
/// How long an effect takes to fade fully in or out.
const FADE_MS: f32 = 2000.0;

/// Effect strengths, 0 (off) to 1, as the renderer takes them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub swirl: f32,
    pub warp: f32,
    pub trails: f32,
}

impl Mix {
    fn get_mut(&mut self, e: Effect) -> &mut f32 {
        match e {
            Effect::Swirl => &mut self.swirl,
            Effect::Warp => &mut self.warp,
            Effect::Trails => &mut self.trails,
        }
    }
}

/// Picks a random combination every `SWITCH_MS` (never the same twice in
/// a row) and fades the strengths toward it.
pub struct Director {
    rng: Rng,
    combo: usize,
    mix: Mix,
    next_ms: u64,
    last_ms: u64,
}

impl Director {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let combo = rng.range(0, COMBOS.len() as i32) as usize;
        Self { rng, combo, mix: Mix::default(), next_ms: 0, last_ms: 0 }
    }

    /// The current combination.
    pub fn combo(&self) -> &'static [Effect] {
        COMBOS[self.combo]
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
        for e in [Effect::Swirl, Effect::Warp, Effect::Trails] {
            let target = if self.combo().contains(&e) { 1.0 } else { 0.0 };
            let s = self.mix.get_mut(e);
            *s = if *s < target { (*s + step).min(target) } else { (*s - step).max(target) };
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
        };
        for e in [Effect::Swirl, Effect::Warp, Effect::Trails] {
            assert_eq!(on(&m, e), if first.contains(&e) { 1.0 } else { 0.0 });
        }
        // A different combination after SWITCH_MS.
        for t in (2520..=SWITCH_MS + 3000).step_by(20) {
            m = d.update(t);
        }
        assert_ne!(d.combo(), first);
        for e in [Effect::Swirl, Effect::Warp, Effect::Trails] {
            assert_eq!(on(&m, e), if d.combo().contains(&e) { 1.0 } else { 0.0 });
        }
    }
}
