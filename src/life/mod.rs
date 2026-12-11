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

/// Simulation steps per second. Each species' `T` then sets how much Lenia
/// time one step is, so species with larger `T` move more slowly.
pub const STEP_HZ: u32 = 25;
