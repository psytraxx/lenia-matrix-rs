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

/// Growth lookup table resolution (entries across `mu ± GLUT_SIGMAS·sigma`).
const GLUT: usize = 1024;
/// Beyond this many sigmas G is -1 to within 1e-5.
const GLUT_SIGMAS: f32 = 5.0;

pub struct Lenia {
    pub a: [f32; N * N],
    /// Kernel spectrum, real because the kernel is even-symmetric; includes
    /// the inverse FFT's 1/N².
    k_hat: [f32; N * N],
    /// FFT work area. Mid-step it holds the half spectrum (columns
    /// `0..=N/2`); after a step, `.re` holds each cell's growth G.
    work: [C; N * N],
    fft: Fft,
    p: Params,
    /// Time multiplier on top of the rule's T: 1 = as specified.
    pub speed: f32,
    /// G(u) sampled over `glut_lo + i / glut_scale`, linearly interpolated:
    /// avoids an `expf` per cell, which on the S3 hides a software float
    /// division.
    glut: [f32; GLUT + 1],
    glut_lo: f32,
    glut_scale: f32,
}

/// The growth function: +1 at `mu`, falling to -1 a few `sigma` away.
pub fn growth(u: f32, mu: f32, sigma: f32) -> f32 {
    let d = u - mu;
    2.0 * exp(-d * d / (2.0 * sigma * sigma)) - 1.0
}

/// Kernel shell: a smooth bump on 0..1, zero at both ends.
fn bump(r: f32) -> f32 {
    if r <= 0.0 || r >= 1.0 {
        0.0
    } else {
        exp(4.0 - 1.0 / (r * (1.0 - r)))
    }
}

impl Lenia {
    pub const EMPTY: Lenia = Lenia {
        a: [0.0; N * N],
        k_hat: [0.0; N * N],
        work: [C::ZERO; N * N],
        fft: Fft::EMPTY,
        p: Params {
            r: 1.0,
            t: 1.0,
            mu: 0.0,
            sigma: 1.0,
            beta: [1.0; 4],
            rings: 1,
        },
        speed: 1.0,
        glut: [0.0; GLUT + 1],
        glut_lo: 0.0,
        glut_scale: 1.0,
    };

    /// Sets the rule and rebuilds the kernel spectrum. Leaves `a` alone.
    pub fn configure(&mut self, p: Params) {
        self.fft.init();
        self.p = p;
        let half = GLUT_SIGMAS * p.sigma;
        self.glut_lo = p.mu - half;
        self.glut_scale = GLUT as f32 / (2.0 * half);
        for (i, g) in self.glut.iter_mut().enumerate() {
            *g = growth(self.glut_lo + i as f32 / self.glut_scale, p.mu, p.sigma);
        }
        let rings = p.rings.clamp(1, 4) as usize;
        let mut sum = 0.0;
        for y in 0..N {
            for x in 0..N {
                // Signed torus offsets, so the kernel is centred on cell 0.
                let dx = if x < N / 2 {
                    x as f32
                } else {
                    x as f32 - N as f32
                };
                let dy = if y < N / 2 {
                    y as f32
                } else {
                    y as f32 - N as f32
                };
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
        self.work[i].re
    }

    /// One Lenia step; returns the mass (sum of A). A, K and U are real,
    /// which the FFTs exploit (about half the work of a plain complex 2D
    /// FFT pair):
    ///
    /// - Rows go two at a time through one complex FFT (`a + i·b`), then are
    ///   split by symmetry: `A[k] = (Z[k] + Z*[N-k]) / 2`,
    ///   `B[k] = (Z[k] - Z*[N-k]) / 2i`.
    /// - A real row's spectrum is Hermitian (`X[N-k] = X*[k]`), so only
    ///   columns `0..=N/2` are transformed, multiplied and inverted.
    /// - Inverse rows go two at a time again: `IFFT(X + i·Y)` yields row `x`
    ///   in `.re` and row `y` in `.im`, rebuilding `k > N/2` from symmetry.
    // In IRAM on the device: the flash cache is shared by both cores, and
    // the renderer's hot loop competes for it.
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.lenia_step"))]
    #[inline(never)]
    pub fn step(&mut self) -> f32 {
        const H: usize = N / 2;
        let w = &mut self.work;
        let mut line = [C::ZERO; N];

        // Forward rows, in pairs.
        for p in (0..N).step_by(2) {
            let (r0, r1) = (p * N, (p + 1) * N);
            for (x, c) in line.iter_mut().enumerate() {
                *c = C {
                    re: self.a[r0 + x],
                    im: self.a[r1 + x],
                };
            }
            self.fft.line(&mut line, false);
            for k in 0..=H {
                let z = line[k];
                let zc = line[(N - k) % N];
                // (z + conj(zc)) / 2 and (z - conj(zc)) / 2i
                w[r0 + k] = C {
                    re: 0.5 * (z.re + zc.re),
                    im: 0.5 * (z.im - zc.im),
                };
                w[r1 + k] = C {
                    re: 0.5 * (z.im + zc.im),
                    im: 0.5 * (zc.re - z.re),
                };
            }
        }

        // Columns 0..=N/2: forward, kernel, inverse.
        for k in 0..=H {
            for y in 0..N {
                line[y] = w[y * N + k];
            }
            self.fft.line(&mut line, false);
            for (y, c) in line.iter_mut().enumerate() {
                let kh = self.k_hat[y * N + k];
                c.re *= kh;
                c.im *= kh;
            }
            self.fft.line(&mut line, true);
            for y in 0..N {
                w[y * N + k] = line[y];
            }
        }

        // Inverse rows in pairs, then growth and the update. Each pair's
        // spectrum is consumed into `line` before its cells are overwritten
        // with G, so the work area can hold G afterwards.
        let dt = self.speed / self.p.t;
        let (lo, scale) = (self.glut_lo, self.glut_scale);
        let mut mass = 0.0;
        for p in (0..N).step_by(2) {
            let (r0, r1) = (p * N, (p + 1) * N);
            for k in 0..N {
                // X[k] and Y[k], extended to k > N/2 by Hermitian symmetry.
                let (x, y) = if k <= H {
                    (w[r0 + k], w[r1 + k])
                } else {
                    let (x, y) = (w[r0 + N - k], w[r1 + N - k]);
                    (
                        C {
                            re: x.re,
                            im: -x.im,
                        },
                        C {
                            re: y.re,
                            im: -y.im,
                        },
                    )
                };
                // X + i·Y
                line[k] = C {
                    re: x.re - y.im,
                    im: x.im + y.re,
                };
            }
            self.fft.line(&mut line, true);
            for (r, u) in [(r0, false), (r1, true)] {
                for x in 0..N {
                    let u = if u { line[x].im } else { line[x].re };
                    let f = (u - lo) * scale;
                    let g = if f >= 0.0 && f < GLUT as f32 {
                        let i = f as usize;
                        let t = f - i as f32;
                        self.glut[i] + (self.glut[i + 1] - self.glut[i]) * t
                    } else {
                        -1.0
                    };
                    let a = &mut self.a[r + x];
                    let new = (*a + dt * g).clamp(0.0, 1.0);
                    mass += new;
                    *a = new;
                    w[r + x] = C { re: g, im: 0.0 };
                }
            }
        }
        mass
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
            *c = C {
                re: (i as f32 * 0.37).sin(),
                im: (i as f32 * 0.11).cos(),
            };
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
        let p = Params {
            r: 6.0,
            t: 10.0,
            mu: 0.15,
            sigma: 0.015,
            beta: [1.0, 0.5, 0.0, 0.0],
            rings: 2,
        };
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
            assert!(
                (l.growth(y * N + x) - g).abs() < 2e-3,
                "({x},{y}) {} vs {g}",
                l.growth(y * N + x)
            );
        }
    }
}
