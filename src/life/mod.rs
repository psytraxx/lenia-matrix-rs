//! Lenia on a 64×64 torus as a kaleidoscope, with a curator that changes
//! scene as soon as growth settles, and the renderer that turns it into panel colours.
//!
//! Hardware-agnostic: no `crate::` paths, no esp crates, math via `util`
//! (libm). `tools/preview` includes this module to run the very same code on
//! a desktop.
//!
//! Data flow: [`world::World`] steps the simulation (core 0 on the device)
//! and publishes [`render::Snapshot`]s; [`show::Show`] blends the last two
//! snapshots for motion smoother than the step rate and draws them, with the
//! effects, onto a display (core 1).
//!
//! Hexagonal: audio comes in and pixels go out only through the traits in
//! [`ports`]; the device, the desktop app and the preview each bring their
//! own adapters.

pub mod audio;
pub mod canvas;
pub mod effects;
pub mod fft;
pub mod lenia;
pub mod palette;
pub mod ports;
pub mod render;
pub mod show;
pub mod species;
pub mod symbols;
pub mod util;
pub mod world;
pub mod zoo;

/// Grid size: one cell per LED. Must be a power of two (FFT).
pub const N: usize = 64;

/// The world is kept mirror-symmetric across both centre lines (a
/// kaleidoscope), so one Q×Q quadrant is all that is seeded, snapshotted and
/// rendered. Lenia's kernel is symmetric, so the rules themselves preserve
/// the symmetry; creatures meet their own reflections at the mirrors.
pub const Q: usize = N / 2;
/// Creature size (kernel radius and pattern), so creatures fit a quadrant
/// without fusing with their own reflections. Lenia is close to
/// scale-invariant: a scaled creature behaves alike. 0.5 gives fine, busy
/// detail; 0.85 bold shapes that still fit.
pub const SCALE: f32 = 0.85;

/// Slow motion: each step advances Lenia time by 1/(T·SLOWDOWN) instead of
/// 1/T, so creatures move and grow this many times slower while the step
/// rate (and smoothness) stays the same.
pub const SLOWDOWN: f32 = 3.0;

/// Simulation steps per second. Each species' `T` (times `SLOWDOWN`) sets
/// how much Lenia time one step is. On the S3 at 240 MHz a step costs
/// ~8.4 ms, so 50 Hz keeps core 0 under half busy.
pub const STEP_HZ: u32 = 50;
