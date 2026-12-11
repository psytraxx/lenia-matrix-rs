//! Lenia on a 64×64 torus, with a curator that keeps it interesting, and the
//! renderer that turns it into panel colours.
//!
//! Hardware-agnostic: no `crate::` paths, no esp crates, math via `util`
//! (libm). `tools/preview` includes this module to run the very same code on
//! a desktop.
//!
//! Data flow: [`world::World`] steps the simulation (core 0 on the device)
//! and publishes [`render::Snapshot`]s; [`render::Renderer`] blends the last
//! two snapshots for motion smoother than the step rate and writes to any
//! [`canvas::Canvas`] (core 1).

pub mod canvas;
pub mod fft;
pub mod lenia;
pub mod render;
pub mod species;
pub mod util;
pub mod world;
pub mod zoo;

/// Grid size: one cell per LED. Must be a power of two (FFT).
pub const N: usize = 64;

/// Kaleidoscope: the world is kept mirror-symmetric across both centre
/// lines, so one 32×32 quadrant is all that is seeded, snapshotted and
/// rendered. Lenia's kernel is symmetric, so the rules themselves preserve
/// the symmetry; creatures meet their own reflections at the mirrors.
pub const KALEIDO: bool = true;
/// Quadrant size in kaleidoscope mode.
pub const Q: usize = N / 2;
/// Creature size in kaleidoscope mode (kernel radius and pattern), so
/// creatures fit a quadrant without fusing with their own reflections.
/// Lenia is close to scale-invariant: a scaled creature behaves alike.
/// 0.5 gives fine, busy detail; 0.85 bold shapes that still fit.
pub const KALEIDO_SCALE: f32 = 0.85;

/// Simulation steps per second: sets how fast creatures move. Each species'
/// `T` then sets how much Lenia time one step is, so species with larger `T`
/// move more slowly. On the S3 at 240 MHz a step costs ~8.7 ms, so 50 Hz
/// keeps core 0 under half busy.
pub const STEP_HZ: u32 = 50;
