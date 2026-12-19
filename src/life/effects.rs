//! Which visual effects and palette run, and how strongly: the policy, kept
//! apart from the renderer. The renderer always runs the same pipeline and
//! only takes a strength per effect from 0 (identity) to 1; switching effects is moving those
//! strengths, which glide over `FADE_MS`, so changes morph instead of
//! cutting.

use core::fmt;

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

/// Every effect.
pub const EFFECTS: [Effect; 10] = [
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
/// The same for what is set from outside, which should answer at once.
const PINNED_FADE_MS: f32 = 350.0;
/// And for what is held: the fade in, and out again within `LETGO_MS`.
const HELD_FADE_MS: f32 = 120.0;
const LETGO_MS: u64 = 400;

/// The effects that are on: never more than two, the one picked first
/// first.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Active([Option<Effect>; 2]);

impl Active {
    fn of(effects: &[Effect]) -> Self {
        effects
            .iter()
            .fold(Self::default(), |active, &e| active.with(e))
    }

    /// With `e` on too, in place of the first if there are two already.
    pub fn with(self, e: Effect) -> Self {
        match self.0 {
            _ if self.iter().any(|on| on == e) => self,
            [None, _] => Self([Some(e), None]),
            [first, None] => Self([first, Some(e)]),
            [_, second] => Self([second, Some(e)]),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Effect> + Clone {
        self.0.into_iter().flatten()
    }
}

impl fmt::Debug for Active {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controls {
    pub effects: Option<Active>,
    /// One of `PALETTES`.
    pub palette: Option<usize>,
    pub sparkle: Option<bool>,
    /// One of `SYMBOLS` held up, or `Some(None)` for none at all.
    pub symbol: Option<Option<usize>>,
    /// What is held down right now, over everything else: `HOLD_` bits.
    pub hold: u8,
}

pub const HOLD_TRAILS: u8 = 1;
pub const HOLD_KALEIDO: u8 = 2;
pub const HOLD_SYMBOL: u8 = 4;

impl Controls {
    /// Everything left to the director.
    pub const AUTO: Controls = Controls {
        effects: None,
        palette: None,
        sparkle: None,
        symbol: None,
        hold: 0,
    };
}

/// What the director has picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub effects: Active,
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
    /// What the effects are fading to.
    effects: Active,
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
    /// What was held, and until when letting go of it still shows.
    held: u8,
    letgo_ms: u64,
}

impl Director {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let combo = rng.range(0, COMBOS.len() as i32) as usize;
        let palette = rng.range(0, PALETTES.len() as i32) as usize;
        let tint = Tint {
            from: PALETTES[palette],
            to: PALETTES[palette],
            t: 256,
        };
        let sparkle = rng.next_u32() & 1 == 1;
        Self {
            rng,
            combo,
            effects: Active::of(COMBOS[combo]),
            mix: Mix {
                tint,
                sparkle: if sparkle { 1.0 } else { 0.0 },
                ..Mix::default()
            },
            next_ms: 0,
            last_ms: 0,
            palette,
            palette_next_ms: 0,
            palette_since_ms: 0,
            sparkle,
            sparkle_next_ms: 0,
            symbol: false,
            symbol_next_ms: 0,
            held: 0,
            letgo_ms: 0,
        }
    }

    /// The current effects and palette.
    pub fn look(&self) -> Look {
        Look {
            effects: self.effects,
            palette: PALETTES[self.palette],
            sparkle: self.sparkle,
            symbol: self.symbol.then(|| SYMBOLS[self.mix.glyph].0),
        }
    }

    /// Advances to `now_ms` under `controls`; returns the strengths to
    /// render with.
    pub fn update(&mut self, now_ms: u64, controls: &Controls) -> Mix {
        let dt = now_ms.saturating_sub(self.last_ms).min(100) as f32;
        self.last_ms = now_ms;

        // What is held, and what was until just now.
        let (hold, pressed) = (controls.hold, controls.hold & !self.held);
        if hold != 0 {
            self.held = hold;
            self.letgo_ms = now_ms + LETGO_MS;
        } else if now_ms >= self.letgo_ms {
            self.held = 0;
        }
        let held = self.held;
        let step = |holds: u8, pinned: bool| match pinned {
            _ if held & holds != 0 => dt / HELD_FADE_MS,
            true => dt / PINNED_FADE_MS,
            false => dt / FADE_MS,
        };

        let pinned = controls.effects.is_some();
        if due(&mut self.next_ms, now_ms, SWITCH_MS, pinned) {
            self.combo = another(&mut self.rng, self.combo, COMBOS.len());
            self.effects = Active::of(COMBOS[self.combo]);
        }
        self.effects = controls.effects.unwrap_or(self.effects);
        let mut effects = self.effects;
        for (bit, e) in [
            (HOLD_TRAILS, Effect::Trails),
            (HOLD_KALEIDO, Effect::Kaleido),
        ] {
            if hold & bit != 0 {
                effects = effects.with(e);
            }
        }
        for e in EFFECTS {
            let on = effects.iter().any(|on| on == e);
            fade(
                self.mix.get_mut(e),
                on,
                step(HOLD_TRAILS | HOLD_KALEIDO, pinned),
            );
        }

        let pinned = controls.sparkle.is_some();
        if due(&mut self.sparkle_next_ms, now_ms, SPARKLE_MS, pinned) {
            self.sparkle = self.rng.next_u32() & 1 == 1;
        }
        self.sparkle = controls.sparkle.unwrap_or(self.sparkle);
        fade(&mut self.mix.sparkle, self.sparkle, step(0, pinned));

        // The glyph only changes unseen: an automatic symbol has long faded
        // out when the next is due, a pinned one waits for that.
        let pinned = controls.symbol.is_some();
        if due(&mut self.symbol_next_ms, now_ms, SYMBOL_EVERY_MS, pinned) {
            self.mix.glyph = another(&mut self.rng, self.mix.glyph, SYMBOLS.len());
            self.symbol = true;
        } else if now_ms + SYMBOL_EVERY_MS >= self.symbol_next_ms + SYMBOL_HOLD_MS {
            self.symbol = false;
        }
        if let Some(pin) = controls.symbol {
            self.symbol = pin == Some(self.mix.glyph);
            if self.mix.symbol == 0.0 {
                self.mix.glyph = pin.unwrap_or(self.mix.glyph);
            }
        }
        if pressed & HOLD_SYMBOL != 0 && self.mix.symbol == 0.0 {
            self.mix.glyph = another(&mut self.rng, self.mix.glyph, SYMBOLS.len());
        }
        fade(
            &mut self.mix.symbol,
            self.symbol || hold & HOLD_SYMBOL != 0,
            step(HOLD_SYMBOL, pinned),
        );

        let pinned = controls.palette.is_some();
        let mut palette = controls.palette.unwrap_or(self.palette);
        if due(&mut self.palette_next_ms, now_ms, PALETTE_MS, pinned) {
            palette = another(&mut self.rng, palette, PALETTES.len());
        }
        let tint = &mut self.mix.tint;
        if palette != self.palette {
            // On from wherever the last fade got to.
            let from = if tint.t >= 128 { tint.to } else { tint.from };
            *tint = Tint {
                from,
                to: PALETTES[palette],
                t: 0,
            };
            self.palette = palette;
            self.palette_since_ms = now_ms;
        }
        if tint.t < 256 {
            let fade_ms = if pinned { PINNED_FADE_MS } else { FADE_MS };
            tint.t = ((now_ms - self.palette_since_ms) as f32 * 256.0 / fade_ms).min(256.0) as u32;
        }
        self.mix
    }
}

/// Whether a change that comes every `every` ms is due, `next` being when.
/// A pin puts it off: a full period follows once that comes off.
fn due(next: &mut u64, now_ms: u64, every: u64, pinned: bool) -> bool {
    let due = !pinned && *next != 0 && now_ms >= *next;
    if pinned || *next == 0 || due {
        *next = now_ms + every;
    }
    due
}

/// A random index below `n`, but not `i`.
fn another(rng: &mut Rng, i: usize, n: usize) -> usize {
    (i + rng.range(1, n as i32) as usize) % n
}

/// Moves strength `s` by `step` toward 1 (`on`) or 0.
fn fade(s: &mut f32, on: bool, step: f32) {
    *s = if on {
        (*s + step).min(1.0)
    } else {
        (*s - step).max(0.0)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `d` over `ms` in 20 ms frames; returns the last one's mix.
    fn run(d: &mut Director, ms: core::ops::RangeInclusive<u64>, controls: &Controls) -> Mix {
        ms.step_by(20)
            .map(|t| d.update(t, controls))
            .last()
            .unwrap()
    }

    #[test]
    fn switches_and_fades() {
        assert!(COMBOS.iter().all(|c| c.len() <= 2));
        let mut d = Director::new(1);
        let first = COMBOS[d.combo];
        // Fades in over FADE_MS; a different combination after SWITCH_MS.
        for ms in [20..=2500, 2520..=SWITCH_MS + 3000] {
            let mut m = run(&mut d, ms, &Controls::AUTO);
            for e in EFFECTS {
                assert_eq!(
                    *m.get_mut(e),
                    if COMBOS[d.combo].contains(&e) {
                        1.0
                    } else {
                        0.0
                    }
                );
            }
        }
        assert_ne!(COMBOS[d.combo], first);
    }

    #[test]
    fn sparkle_comes_and_goes() {
        let mut d = Director::new(3);
        let seen: Vec<f32> = (20..=SPARKLE_MS * 20)
            .step_by(20)
            .map(|t| d.update(t, &Controls::AUTO).sparkle)
            .collect();
        assert!(seen.iter().all(|s| (0.0..=1.0).contains(s)));
        assert!(seen.contains(&0.0) && seen.contains(&1.0));
    }

    #[test]
    fn symbols_surface_and_change() {
        let mut d = Director::new(5);
        let mixes: Vec<Mix> = (20..=SYMBOL_EVERY_MS * 5)
            .step_by(20)
            .map(|t| d.update(t, &Controls::AUTO))
            .collect();
        assert!(mixes.iter().all(|m| (0.0..=1.0).contains(&m.symbol)));
        let mut glyphs: Vec<usize> = mixes
            .iter()
            .filter(|m| m.symbol == 1.0)
            .map(|m| m.glyph)
            .collect();
        let shown = glyphs.len() as u64 * 20;
        // Four full holds (the fifth starts at the very end), each a new symbol.
        glyphs.dedup();
        assert_eq!(glyphs.len(), 4);
        assert!(
            shown.abs_diff(4 * (SYMBOL_HOLD_MS - 2000)) <= 100,
            "{shown}"
        );
    }

    #[test]
    fn pins_hold_and_release() {
        let mut d = Director::new(9);
        // The third takes the place of the first.
        let effects = Active::of(&[Effect::Warp, Effect::Neon, Effect::Swirl]);
        let pins = Controls {
            effects: Some(effects),
            palette: Some(2),
            sparkle: Some(true),
            symbol: Some(Some(3)),
            ..Controls::AUTO
        };
        // Held through several automatic periods, fully faded in.
        let m = run(&mut d, 20..=SWITCH_MS * 3, &pins);
        let look = d.look();
        assert_eq!((look.effects, look.palette), (effects, PALETTES[2]));
        assert_eq!((m.swirl, m.neon, m.warp), (1.0, 1.0, 0.0));
        assert_eq!((m.tint.to, m.tint.t), (PALETTES[2], 256));
        assert_eq!((m.sparkle, m.symbol, m.glyph), (1.0, 1.0, 3));
        // No symbol at all.
        let none = Controls {
            symbol: Some(None),
            ..pins
        };
        assert_eq!(
            run(&mut d, SWITCH_MS * 3..=SWITCH_MS * 6, &none).symbol,
            0.0
        );
        // Released: the director picks again.
        run(
            &mut d,
            SWITCH_MS * 6..=SWITCH_MS * 7 + 1000,
            &Controls::AUTO,
        );
        assert_ne!(d.look().effects, effects);
    }

    #[test]
    fn holds_answer_at_once() {
        let mut d = Director::new(13);
        let two = Active::of(&[Effect::Swirl, Effect::Neon]);
        let none = Controls {
            effects: Some(two),
            symbol: Some(None),
            ..Controls::AUTO
        };
        let held = Controls {
            hold: HOLD_KALEIDO | HOLD_SYMBOL,
            ..none
        };
        for (ms, controls, on) in [
            (20..=5000, none, 0.0),
            (5020..=5200, held, 1.0),
            (5220..=5400, none, 0.0),
        ] {
            let m = run(&mut d, ms, &controls);
            assert_eq!((m.kaleido, m.symbol, m.trails), (on, on, 0.0));
            assert_eq!((m.swirl, m.neon), (1.0 - on, 1.0));
        }
    }

    #[test]
    fn palettes_cycle_and_fade() {
        let mut d = Director::new(7);
        let first = d.look().palette;
        assert_eq!(
            d.update(20, &Controls::AUTO).tint,
            Tint {
                from: first,
                to: first,
                t: 256
            }
        );
        let mid = run(&mut d, 40..=PALETTE_MS + 1020, &Controls::AUTO).tint;
        assert_eq!((mid.from, mid.to), (first, d.look().palette));
        assert_ne!(mid.to, first);
        assert!(mid.t > 0 && mid.t < 256);
        assert_eq!(
            run(
                &mut d,
                PALETTE_MS + 1040..=PALETTE_MS + 3020,
                &Controls::AUTO
            )
            .tint
            .t,
            256
        );
    }
}
