//! Lenia (Bert Chan, 2019): continuous cellular automaton on the torus.
//!
//! Each step: U = K ∗ A (ring kernel, via FFT), G = growth(U), A += G/T,
//! clipped to 0..=1.

use super::N;
use super::fft::{C, Fft};
use super::util::{exp, floor, sqrt};

/// One species' rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Kernel radius in cells.
    pub r: f32,
    /// Steps per unit of Lenia time (dt = 1/T).
    pub t: f32,
    /// Growth centre and width.
    pub mu: f32,
    pub sigma: f32,
    /// Ring heights from the centre outwards; one entry is a single ring.
    pub beta: [f32; 4],
    pub rings: u8,
}

/// Per-step statistics, for the curator.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Sum of A.
    pub mass: f32,
    /// Sum of |ΔA| this step.
    pub motion: f32,
}

pub struct Lenia {
    pub a: [f32; N * N],
    /// Kernel spectrum, real because the kernel is even-symmetric; includes
    /// the inverse FFT's 1/N².
    k_hat: [f32; N * N],
    /// FFT work area. After a step, `.im` holds each cell's growth G.
    work: [C; N * N],
    fft: Fft,
    p: Params,
}

/// Kernel shell: a smooth bump on 0..1, zero at both ends.
fn bump(r: f32) -> f32 {
    if r <= 0.0 || r >= 1.0 { 0.0 } else { exp(4.0 - 1.0 / (r * (1.0 - r))) }
}

impl Lenia {
    pub const EMPTY: Lenia = Lenia {
        a: [0.0; N * N],
        k_hat: [0.0; N * N],
        work: [C::ZERO; N * N],
        fft: Fft::EMPTY,
        p: Params { r: 1.0, t: 1.0, mu: 0.0, sigma: 1.0, beta: [1.0; 4], rings: 1 },
    };

    /// Sets the rule and rebuilds the kernel spectrum. Leaves `a` alone.
    pub fn configure(&mut self, p: Params) {
        self.fft.init();
        self.p = p;
        let rings = p.rings.clamp(1, 4) as usize;
        let mut sum = 0.0;
        for y in 0..N {
            for x in 0..N {
                // Signed torus offsets, so the kernel is centred on cell 0.
                let dx = if x < N / 2 { x as f32 } else { x as f32 - N as f32 };
                let dy = if y < N / 2 { y as f32 } else { y as f32 - N as f32 };
                let d = sqrt(dx * dx + dy * dy) / p.r;
                let k = if d < 1.0 {
                    let br = d * rings as f32;
                    let i = floor(br);
                    p.beta[i as usize] * bump(br - i)
                } else {
                    0.0
                };
                sum += k;
                self.work[y * N + x] = C { re: k, im: 0.0 };
            }
        }
        for c in self.work.iter_mut() {
            c.re /= sum;
        }
        self.fft.grid(&mut self.work, false);
        let norm = 1.0 / (N * N) as f32;
        for (k, c) in self.k_hat.iter_mut().zip(self.work.iter()) {
            *k = c.re * norm;
        }
    }

    /// Growth G of cell `i` from the last step, in -1..=1.
    pub fn growth(&self, i: usize) -> f32 {
        self.work[i].im
    }

    pub fn step(&mut self) -> Stats {
        for (w, &a) in self.work.iter_mut().zip(self.a.iter()) {
            *w = C { re: a, im: 0.0 };
        }
        self.fft.grid(&mut self.work, false);
        for (w, &k) in self.work.iter_mut().zip(self.k_hat.iter()) {
            w.re *= k;
            w.im *= k;
        }
        self.fft.grid(&mut self.work, true);

        let inv_2s2 = 1.0 / (2.0 * self.p.sigma * self.p.sigma);
        let dt = 1.0 / self.p.t;
        let mu = self.p.mu;
        let mut st = Stats::default();
        for (w, a) in self.work.iter_mut().zip(self.a.iter_mut()) {
            let d = w.re - mu;
            let g = 2.0 * exp(-d * d * inv_2s2) - 1.0;
            let new = (*a + dt * g).clamp(0.0, 1.0);
            st.motion += (new - *a).abs();
            st.mass += new;
            *a = new;
            w.im = g;
        }
        st
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_roundtrip_and_matches_dft() {
        let mut f = Fft::EMPTY;
        f.init();
        let mut x = [C::ZERO; N];
        for (i, c) in x.iter_mut().enumerate() {
            *c = C { re: (i as f32 * 0.37).sin(), im: (i as f32 * 0.11).cos() };
        }
        let orig = x;
        f.line(&mut x, false);
        for k in [0, 1, 5, 31, 63] {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (n, c) in orig.iter().enumerate() {
                let a = -std::f64::consts::TAU * (k * n) as f64 / N as f64;
                re += c.re as f64 * a.cos() - c.im as f64 * a.sin();
                im += c.re as f64 * a.sin() + c.im as f64 * a.cos();
            }
            assert!((x[k].re as f64 - re).abs() < 1e-3 && (x[k].im as f64 - im).abs() < 1e-3);
        }
        f.line(&mut x, true);
        for (a, b) in x.iter().zip(orig.iter()) {
            assert!((a.re / N as f32 - b.re).abs() < 1e-5);
            assert!((a.im / N as f32 - b.im).abs() < 1e-5);
        }
    }

    #[test]
    fn convolution_matches_direct_sum() {
        let p = Params { r: 6.0, t: 10.0, mu: 0.15, sigma: 0.015, beta: [1.0, 0.5, 0.0, 0.0], rings: 2 };
        let mut l = Box::new(Lenia::EMPTY);
        l.configure(p);
        for (i, a) in l.a.iter_mut().enumerate() {
            *a = (super::super::util::hash(i as u32) >> 8) as f32 / (1 << 24) as f32;
        }
        let a0 = l.a;
        // Direct convolution with the same (normalized) kernel.
        let mut kern = Vec::new();
        let mut sum = 0.0;
        for dy in -7i32..=7 {
            for dx in -7i32..=7 {
                let d = ((dx * dx + dy * dy) as f32).sqrt() / p.r;
                if d < 1.0 {
                    let br = d * 2.0;
                    let i = br.floor();
                    let k = p.beta[i as usize] * bump(br - i);
                    sum += k;
                    kern.push((dx, dy, k));
                }
            }
        }
        l.step();
        for &(x, y) in &[(0usize, 0usize), (10, 50), (63, 63), (31, 7)] {
            let mut u = 0.0;
            for &(dx, dy, k) in &kern {
                let sx = (x as i32 + dx).rem_euclid(N as i32) as usize;
                let sy = (y as i32 + dy).rem_euclid(N as i32) as usize;
                u += a0[sy * N + sx] * k / sum;
            }
            let d = u - p.mu;
            let g = 2.0 * (-d * d / (2.0 * p.sigma * p.sigma)).exp() - 1.0;
            assert!((l.growth(y * N + x) - g).abs() < 2e-3, "({x},{y}) {} vs {g}", l.growth(y * N + x));
        }
    }
}
