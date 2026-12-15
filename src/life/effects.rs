//! Which visual effects and palette run, and how strongly: the policy, kept
//! apart from the renderer. The renderer always runs the same pipeline and
//! only takes a strength per effect from 0 (identity) to 1; switching effects is moving those
//! strengths, which glide over `FADE_MS`, so changes morph instead of
//! cutting.

use super::palette::{PALETTES, Palette, Tint};
use super::symbols::SYMBOLS;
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
    /// Flying through a tube whose wall is the world.
    Tunnel,
    /// A second, six-fold kaleidoscope, turning: creatures become stars.
    Kaleido,
    /// Square rings light up to the beat, like an LED wall.
    Chase,
    /// Only the creatures' outlines, in running rainbow rings.
    Neon,
    /// The further out, the older the picture.
    Slitscan,
}

/// Every effect, for fading each toward its target.
const EFFECTS: [Effect; 10] = [
    Effect::Swirl,
    Effect::Warp,
    Effect::Trails,
    Effect::Swish,
    Effect::Anaglyph,
    Effect::Tunnel,
    Effect::Kaleido,
    Effect::Chase,
    Effect::Neon,
    Effect::Slitscan,
];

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
    &[Effect::Tunnel],
    &[Effect::Kaleido],
    &[Effect::Chase],
    &[Effect::Neon],
    &[Effect::Slitscan],
    &[Effect::Tunnel, Effect::Trails],
    &[Effect::Kaleido, Effect::Neon],
];
/// How long a combination stays.
pub const SWITCH_MS: u64 = 30_000;
/// How often sparkle is switched on or off by a coin toss, on its own, over
/// whatever effects and palette run.
pub const SPARKLE_MS: u64 = 15_000;
/// How often a symbol surfaces (a different one each time), and how long
/// it holds before fading out again.
pub const SYMBOL_EVERY_MS: u64 = 30_000;
pub const SYMBOL_HOLD_MS: u64 = 6_000;
/// How long a palette stays (out of step with the effects, so the two
/// layers recombine).
pub const PALETTE_MS: u64 = 20_000;
/// How long an effect takes to fade fully in or out, and a palette to
/// fade into the next.
const FADE_MS: f32 = 2000.0;

/// Effect strengths, 0 (off) to 1, the palette and the symbol, as the
/// renderer takes them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub swirl: f32,
    pub warp: f32,
    pub trails: f32,
    pub swish: f32,
    pub anaglyph: f32,
    pub tunnel: f32,
    pub kaleido: f32,
    pub chase: f32,
    pub neon: f32,
    pub slitscan: f32,
    pub sparkle: f32,
    pub tint: Tint,
    /// The symbol's strength, and which of `SYMBOLS` it is.
    pub symbol: f32,
    pub glyph: usize,
}

/// Choices made from outside (the device's web page): each group either
/// left to the director (`None`) or pinned. A pin holds until it is taken
/// off; the director then goes on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    /// One of `COMBOS`.
    pub combo: Option<usize>,
    /// One of `PALETTES`.
    pub palette: Option<usize>,
    pub sparkle: Option<bool>,
    /// One of `SYMBOLS` held up, or `Some(None)` for none at all.
    pub symbol: Option<Option<usize>>,
}

impl Controls {
    /// Everything left to the director.
    pub const AUTO: Controls = Controls { combo: None, palette: None, sparkle: None, symbol: None };
}

/// What the director has picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub effects: &'static [Effect],
    pub palette: Palette,
    pub sparkle: bool,
    /// The symbol showing, by name.
    pub symbol: Option<&'static str>,
}

impl Mix {
    /// `effects` at full strength, nothing else.
    #[allow(dead_code)] // the preview's clips
    pub fn of(effects: &[Effect]) -> Self {
        let mut mix = Self::default();
        for &e in effects {
            *mix.get_mut(e) = 1.0;
        }
        mix
    }

    fn get_mut(&mut self, e: Effect) -> &mut f32 {
        match e {
            Effect::Swirl => &mut self.swirl,
            Effect::Warp => &mut self.warp,
            Effect::Trails => &mut self.trails,
            Effect::Swish => &mut self.swish,
            Effect::Anaglyph => &mut self.anaglyph,
            Effect::Tunnel => &mut self.tunnel,
            Effect::Kaleido => &mut self.kaleido,
            Effect::Chase => &mut self.chase,
            Effect::Neon => &mut self.neon,
            Effect::Slitscan => &mut self.slitscan,
        }
    }
}

/// Picks a random combination every `SWITCH_MS` and a random palette every
/// `PALETTE_MS` (never the same twice in a row), tosses sparkle on or off
/// every `SPARKLE_MS`, raises a symbol every `SYMBOL_EVERY_MS` for
/// `SYMBOL_HOLD_MS`, and fades toward them; whatever [`Controls`] pins it
/// takes instead.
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
    symbol: bool,
    symbol_next_ms: u64,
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
            symbol: false,
            symbol_next_ms: 0,
        }
    }

    /// The current combination.
    pub fn combo(&self) -> &'static [Effect] {
        COMBOS[self.combo]
    }

    /// The current effects and palette.
    pub fn look(&self) -> Look {
        Look {
            effects: self.combo(),
            palette: PALETTES[self.palette],
            sparkle: self.sparkle,
            symbol: self.symbol.then(|| SYMBOLS[self.mix.glyph].0),
        }
    }

    /// Advances to `now_ms` under `controls`; returns the strengths to
    /// render with.
    pub fn update(&mut self, now_ms: u64, controls: &Controls) -> Mix {
        if let Some(c) = controls.combo {
            // A full period once the pin comes off.
            self.combo = c;
            self.next_ms = now_ms + SWITCH_MS;
        } else if self.next_ms == 0 {
            self.next_ms = now_ms + SWITCH_MS;
        } else if now_ms >= self.next_ms {
            let k = self.rng.range(1, COMBOS.len() as i32) as usize;
            self.combo = (self.combo + k) % COMBOS.len();
            self.next_ms = now_ms + SWITCH_MS;
        }
        let step = now_ms.saturating_sub(self.last_ms).min(100) as f32 / FADE_MS;
        self.last_ms = now_ms;
        for e in EFFECTS {
            let on = self.combo().contains(&e);
            fade(self.mix.get_mut(e), on, step);
        }
        if let Some(on) = controls.sparkle {
            self.sparkle = on;
            self.sparkle_next_ms = now_ms + SPARKLE_MS;
        } else if self.sparkle_next_ms == 0 {
            self.sparkle_next_ms = now_ms + SPARKLE_MS;
        } else if now_ms >= self.sparkle_next_ms {
            self.sparkle = self.rng.next_u32() & 1 == 1;
            self.sparkle_next_ms = now_ms + SPARKLE_MS;
        }
        fade(&mut self.mix.sparkle, self.sparkle, step);
        if let Some(pin) = controls.symbol {
            self.symbol_next_ms = now_ms + SYMBOL_EVERY_MS;
            self.symbol = pin == Some(self.mix.glyph);
            // Another symbol: fade this one out first, then switch unseen.
            if let Some(g) = pin
                && self.mix.symbol == 0.0
            {
                self.mix.glyph = g;
            }
        } else if self.symbol_next_ms == 0 {
            self.symbol_next_ms = now_ms + SYMBOL_EVERY_MS;
        } else if now_ms >= self.symbol_next_ms {
            // Long faded out by now, so the glyph changes unseen.
            let k = self.rng.range(1, SYMBOLS.len() as i32) as usize;
            self.mix.glyph = (self.mix.glyph + k) % SYMBOLS.len();
            self.symbol = true;
            self.symbol_next_ms = now_ms + SYMBOL_EVERY_MS;
        } else if self.symbol && now_ms + SYMBOL_EVERY_MS >= self.symbol_next_ms + SYMBOL_HOLD_MS {
            self.symbol = false;
        }
        fade(&mut self.mix.symbol, self.symbol, step);
        if let Some(p) = controls.palette {
            if p != self.palette {
                self.fade_to(p, now_ms);
            }
            self.palette_next_ms = now_ms + PALETTE_MS;
        } else if self.palette_next_ms == 0 {
            self.palette_next_ms = now_ms + PALETTE_MS;
        } else if now_ms >= self.palette_next_ms {
            let k = self.rng.range(1, PALETTES.len() as i32) as usize;
            self.fade_to((self.palette + k) % PALETTES.len(), now_ms);
            self.palette_next_ms = now_ms + PALETTE_MS;
        }
        if self.mix.tint.t < 256 {
            self.mix.tint.t = ((now_ms - self.palette_since_ms) as f32 * 256.0 / FADE_MS).min(256.0) as u32;
        }
        self.mix
    }

    /// Starts fading to palette `p`, on from wherever the last fade got to.
    fn fade_to(&mut self, p: usize, now_ms: u64) {
        let from = if self.mix.tint.t >= 128 { self.mix.tint.to } else { self.mix.tint.from };
        self.palette = p;
        self.mix.tint = Tint { from, to: PALETTES[p], t: 0 };
        self.palette_since_ms = now_ms;
    }
}

/// Moves strength `s` by `step` toward 1 (`on`) or 0.
fn fade(s: &mut f32, on: bool, step: f32) {
    *s = if on { (*s + step).min(1.0) } else { (*s - step).max(0.0) };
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
            m = d.update(t, &Controls::AUTO);
        }
        let on = |m: &Mix, e: Effect| *m.clone().get_mut(e);
        for e in EFFECTS {
            assert_eq!(on(&m, e), if first.contains(&e) { 1.0 } else { 0.0 });
        }
        // A different combination after SWITCH_MS.
        for t in (2520..=SWITCH_MS + 3000).step_by(20) {
            m = d.update(t, &Controls::AUTO);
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
            let m = d.update(t, &Controls::AUTO);
            assert!((0.0..=1.0).contains(&m.sparkle));
            on |= m.sparkle == 1.0;
            off |= m.sparkle == 0.0;
        }
        assert!(on && off);
    }

    #[test]
    fn symbols_surface_and_change() {
        let mut d = Director::new(5);
        let (mut shown, mut glyphs) = (0u64, Vec::new());
        for t in (20..=SYMBOL_EVERY_MS * 5).step_by(20) {
            let m = d.update(t, &Controls::AUTO);
            assert!((0.0..=1.0).contains(&m.symbol));
            if m.symbol == 1.0 {
                shown += 20;
                if glyphs.last() != Some(&m.glyph) {
                    glyphs.push(m.glyph);
                }
            }
        }
        // Four full holds (the fifth starts at the very end), each a new symbol.
        assert_eq!(glyphs.len(), 4);
        assert!(glyphs.windows(2).all(|w| w[0] != w[1]));
        assert!(shown.abs_diff(4 * (SYMBOL_HOLD_MS - 2000)) <= 100, "{shown}");
    }

    #[test]
    fn pins_hold_and_release() {
        let mut d = Director::new(9);
        let pins = Controls { combo: Some(7), palette: Some(2), sparkle: Some(true), symbol: Some(Some(3)) };
        let mut m = Mix::default();
        for t in (20..=SWITCH_MS * 3).step_by(20) {
            m = d.update(t, &pins);
        }
        // Held through several automatic periods, fully faded in.
        let look = d.look();
        assert_eq!(look.effects, COMBOS[7]);
        assert_eq!(look.palette, PALETTES[2]);
        assert_eq!((m.tint.to, m.tint.t), (PALETTES[2], 256));
        assert_eq!((m.sparkle, m.symbol, m.glyph), (1.0, 1.0, 3));
        // No symbol at all.
        let none = Controls { symbol: Some(None), ..pins };
        for t in (SWITCH_MS * 3..=SWITCH_MS * 6).step_by(20) {
            m = d.update(t, &none);
        }
        assert_eq!(m.symbol, 0.0);
        // Released: the director picks again.
        let start = d.look();
        for t in (SWITCH_MS * 6..=SWITCH_MS * 7 + 1000).step_by(20) {
            d.update(t, &Controls::AUTO);
        }
        assert_ne!(d.look().effects, start.effects);
    }

    #[test]
    fn palettes_cycle_and_fade() {
        let mut d = Director::new(7);
        let first = d.look().palette;
        assert_eq!(d.update(20, &Controls::AUTO).tint, Tint { from: first, to: first, t: 256 });
        for t in (40..=PALETTE_MS + 1000).step_by(20) {
            d.update(t, &Controls::AUTO);
        }
        let mid = d.update(PALETTE_MS + 1020, &Controls::AUTO).tint;
        assert_eq!((mid.from, mid.to), (first, d.look().palette));
        assert_ne!(mid.to, first);
        assert!(mid.t > 0 && mid.t < 256);
        for t in (PALETTE_MS + 1040..=PALETTE_MS + 3000).step_by(20) {
            d.update(t, &Controls::AUTO);
        }
        assert_eq!(d.update(PALETTE_MS + 3020, &Controls::AUTO).tint.t, 256);
    }
}
