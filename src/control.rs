//! What the web page ([`crate::net::web`]) has set, shared by both cores:
//! the pins for the show and whether it reacts to audio. The look the show
//! is on goes the other way, for the page to show.

use core::cell::Cell;
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

use crate::life::effects::{Controls, Look};

static CONTROLS: Mutex<CriticalSectionRawMutex, Cell<Controls>> = Mutex::new(Cell::new(Controls::AUTO));
static LOOK: Mutex<CriticalSectionRawMutex, Cell<Option<Look>>> = Mutex::new(Cell::new(None));
static AUDIO: AtomicBool = AtomicBool::new(true);

/// Whether the show reacts to audio; off, it runs as in silence.
pub(crate) fn audio() -> bool {
    AUDIO.load(Ordering::Relaxed)
}

pub(crate) fn set_audio(on: bool) {
    AUDIO.store(on, Ordering::Relaxed);
}

/// The pins, as the show takes them.
pub(crate) fn controls() -> Controls {
    CONTROLS.lock(|c| c.get())
}

pub(crate) fn set_controls(controls: Controls) {
    CONTROLS.lock(|c| c.set(controls));
}

/// The look the show is on, once it has started.
pub(crate) fn look() -> Option<Look> {
    LOOK.lock(|l| l.get())
}

pub(crate) fn publish(look: Look) {
    LOOK.lock(|l| l.set(Some(look)));
}
