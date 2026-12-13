//! What the web page ([`crate::net::web`]) has set, shared by both cores:
//! the pins for the show, the panel's brightness and a request for the next
//! scene. The look the show is on goes the other way, for the page to show.

use core::cell::Cell;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

use crate::life::effects::{Controls, Look};

static CONTROLS: Mutex<CriticalSectionRawMutex, Cell<Controls>> = Mutex::new(Cell::new(Controls::AUTO));
static LOOK: Mutex<CriticalSectionRawMutex, Cell<Option<Look>>> = Mutex::new(Cell::new(None));
/// 0 = dark, 255 = full (the start), applied as the OE (on-time) window so
/// every bit plane's levels stay usable.
static BRIGHTNESS: AtomicU8 = AtomicU8::new(255);
static SKIP: AtomicBool = AtomicBool::new(false);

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

/// The panel's brightness (its OE window), 0..=255.
pub(crate) fn brightness() -> u8 {
    BRIGHTNESS.load(Ordering::Relaxed)
}

pub(crate) fn set_brightness(level: u8) {
    BRIGHTNESS.store(level, Ordering::Relaxed);
}

/// Asks for the next scene.
pub(crate) fn skip() {
    SKIP.store(true, Ordering::Relaxed);
}

/// Whether the next scene was asked for since the last call.
pub(crate) fn take_skip() -> bool {
    SKIP.swap(false, Ordering::Relaxed)
}
