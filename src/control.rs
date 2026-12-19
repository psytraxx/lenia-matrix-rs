//! What the web page ([`crate::net::web`]) has set, shared by both cores.
//! The look the show is on goes the other way, for the page to show.

use core::cell::Cell;

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

use crate::life::effects::{Controls, Look};

/// Held down: the whole panel dark. (The other `hold` bits are the core's.)
pub(crate) const HOLD_BLACKOUT: u8 = 128;
/// What is held is let go after this long unless it is held anew, so a
/// phone that drops off the network doesn't leave the panel dark.
const HOLD_MS: u64 = 2500;

#[derive(Clone, Copy)]
pub(crate) struct Settings {
    /// The pins for the show.
    pub controls: Controls,
    /// Whether the show reacts to audio; off, it runs as in silence.
    pub audio: bool,
    /// In percent.
    pub brightness: u8,
    /// Whether the picture stands still: nothing is drawn.
    pub frozen: bool,
    /// When `controls.hold` was last set.
    pub held_ms: u64,
}

static SETTINGS: Mutex<CriticalSectionRawMutex, Cell<Settings>> = Mutex::new(Cell::new(Settings {
    controls: Controls::AUTO,
    audio: true,
    brightness: 100,
    frozen: false,
    held_ms: 0,
}));
static LOOK: Mutex<CriticalSectionRawMutex, Cell<Option<Look>>> = Mutex::new(Cell::new(None));

pub(crate) fn settings() -> Settings {
    SETTINGS.lock(|s| s.get())
}

/// Changes the settings with `f`, unless it gives up halfway.
pub(crate) fn change(f: impl FnOnce(&mut Settings) -> Option<()>) -> Option<()> {
    SETTINGS.lock(|cell| {
        let mut s = cell.get();
        f(&mut s)?;
        cell.set(s);
        Some(())
    })
}

impl Settings {
    fn hold(&self, now_ms: u64) -> u8 {
        if now_ms.saturating_sub(self.held_ms) < HOLD_MS {
            self.controls.hold
        } else {
            0
        }
    }

    /// What the show takes.
    pub(crate) fn controls(&self, now_ms: u64) -> Controls {
        Controls {
            hold: self.hold(now_ms) & !HOLD_BLACKOUT,
            ..self.controls
        }
    }

    /// The panel's brightness, 0 = dark, 255 = full.
    pub(crate) fn level(&self, now_ms: u64) -> u8 {
        if self.hold(now_ms) & HOLD_BLACKOUT != 0 {
            0
        } else {
            (self.brightness as u32 * 255 / 100) as u8
        }
    }
}

/// The look the show is on, once it has started.
pub(crate) fn look() -> Option<Look> {
    LOOK.lock(|l| l.get())
}

pub(crate) fn publish(look: Look) {
    LOOK.lock(|l| l.set(Some(look)));
}
