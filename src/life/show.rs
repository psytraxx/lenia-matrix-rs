//! The visual side of the core: the renderer and the effect director, fed
//! from any [`AudioIn`] and drawing onto any [`Canvas`].

use super::effects::{Controls, Director, Look};
use super::ports::{AudioIn, Canvas, Profile};
use super::render::{Cues, Renderer, Snapshot};

pub struct Show<'a> {
    renderer: &'a mut Renderer,
    director: Director,
    look: Look,
    controls: Controls,
}

impl<'a> Show<'a> {
    /// Runs on `renderer` (an `EMPTY` one, too large for a task's stack).
    pub fn new(renderer: &'a mut Renderer, profile: Profile, seed: u32) -> Self {
        renderer.start(profile);
        let director = Director::new(seed);
        Self {
            renderer,
            look: director.look(),
            director,
            controls: Controls::AUTO,
        }
    }

    /// The effects and palette running now.
    pub fn look(&self) -> Look {
        self.look
    }

    /// Pins what `controls` pins from the next frame on; the rest stays
    /// automatic.
    pub fn control(&mut self, controls: Controls) {
        self.controls = controls;
    }

    /// Draws one frame at `now_ms`: `prev` blended toward `cur` by `t`
    /// (0..=256). Returns the new look when it just switched.
    pub fn frame<A: AudioIn, C: Canvas>(
        &mut self,
        prev: &Snapshot,
        cur: &Snapshot,
        t: u32,
        now_ms: u64,
        audio: &A,
        canvas: &mut C,
    ) -> Option<Look> {
        let mix = self.director.update(now_ms, &self.controls);
        let cues = Cues {
            now_ms,
            audio: audio.audio(now_ms),
            mix,
        };
        self.renderer.render(prev, cur, t, &cues, canvas);
        let switched = self.director.look() != self.look;
        self.look = self.director.look();
        switched.then_some(self.look)
    }
}
