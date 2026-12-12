//! The core's two edges (ports): live audio coming in, pixels going out.
//! Each front end supplies the adapters: the device listens for AudioSync
//! packets over WiFi and draws into the HUB75 framebuffer; the desktop app
//! analyses the soundcard and draws into a window; the preview runs silent
//! and writes images.

use embedded_graphics::pixelcolor::Rgb888;

use super::audio::Audio;

/// Audio in: the current audio at `now_ms`, or `None` while there is none
/// (no sender, silence for too long, no capture device).
pub trait AudioIn {
    fn audio(&self, now_ms: u64) -> Option<Audio>;
}

/// How a display turns levels into light: `gamma` (2.0 for LEDs, which are
/// linear; 1.0 for a monitor, which already applies one) and the bits per
/// channel it shows (`planes`, 1..=8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub gamma: f32,
    pub planes: u32,
}

/// Display out: a 64×64 surface (the panel's coordinates) a finished frame
/// is written to, one pixel at a time.
pub trait Canvas {
    const PROFILE: Profile;
    fn set(&mut self, x: i32, y: i32, c: Rgb888);
}
