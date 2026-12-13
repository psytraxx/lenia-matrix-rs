//! What the web page ([`crate::net::web`]) has pinned, shared by both
//! cores. The look the show is on goes the other way, for the page to show.

use core::cell::Cell;

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};

use crate::life::effects::{Controls, Look};

static CONTROLS: Mutex<CriticalSectionRawMutex, Cell<Controls>> = Mutex::new(Cell::new(Controls::AUTO));
static LOOK: Mutex<CriticalSectionRawMutex, Cell<Option<Look>>> = Mutex::new(Cell::new(None));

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
