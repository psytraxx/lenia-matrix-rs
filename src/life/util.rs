//! Math and randomness helpers.
//!
//! Math goes through `libm` explicitly, so the same code builds on the
//! `no_std` device and on the host preview, and gives identical results on
//! both (`f32` inherent methods differ by platform).

pub fn exp(x: f32) -> f32 {
    libm::expf(x)
}

pub fn sqrt(x: f32) -> f32 {
    libm::sqrtf(x)
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

pub fn floor(x: f32) -> f32 {
    libm::floorf(x)
}

/// Stateless integer hash (lowbias32).
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// xorshift32 generator.
pub struct Rng(u32);

impl Rng {
    pub const fn zero() -> Self {
        Self(1)
    }

    pub fn new(seed: u32) -> Self {
        Self(hash(seed) | 1)
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `lo..hi`.
    pub fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next_u32() % (hi - lo).max(1) as u32) as i32
    }
}

pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}
