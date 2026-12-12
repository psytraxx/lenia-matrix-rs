//! The visual side of the core: the renderer and the effect director, fed
//! from any [`AudioIn`] and drawing onto any [`Canvas`].

use super::effects::{Director, Effect};
use super::ports::{AudioIn, Canvas, Profile};
use super::render::{Cues, Renderer, Snapshot};

pub struct Show {
    renderer: Renderer,
    director: Director,
    combo: &'static [Effect],
}

impl Show {
    pub fn new(profile: Profile, seed: u32) -> Self {
        let director = Director::new(seed);
        Self { renderer: Renderer::new(profile), combo: director.combo(), director }
    }

    /// The effects running now.
    pub fn effects(&self) -> &'static [Effect] {
        self.combo
    }

    /// Draws one frame at `now_ms`: `prev` blended toward `cur` by `t`
    /// (0..=256). Returns the new effects when the director just switched.
    pub fn frame<A: AudioIn, C: Canvas>(
        &mut self,
        prev: &Snapshot,
        cur: &Snapshot,
        t: u32,
        now_ms: u64,
        audio: &A,
        canvas: &mut C,
    ) -> Option<&'static [Effect]> {
        let cues = Cues { now_ms, audio: audio.audio(now_ms), mix: self.director.update(now_ms) };
        self.renderer.render(prev, cur, t, &cues, canvas);
        let switched = self.director.combo() != self.combo;
        self.combo = self.director.combo();
        switched.then_some(self.combo)
    }
}
