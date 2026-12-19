//! Radix-2 complex FFT for the `N`×`N` torus, in f32 on the S3's scalar FPU.
//!
//! The grid is a power of two and Lenia's convolution is circular, so the
//! kernel convolution is a pointwise product in frequency space: two 2D FFTs
//! per step instead of ~N²·πR² multiply-adds.

use super::N;

const LOG2N: u32 = N.trailing_zeros();

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct C {
    pub re: f32,
    pub im: f32,
}

impl C {
    pub const ZERO: C = C { re: 0.0, im: 0.0 };
}

pub struct Fft {
    /// `exp(-2πik/N)` for `k < N/2`.
    tw: [C; N / 2],
    /// Bit-reversed index permutation.
    rev: [u8; N],
}

impl Fft {
    /// Uninitialized tables; call [`Self::init`] before use. `const` so the
    /// owner can live in a static without being built on a task stack.
    pub const EMPTY: Fft = Fft {
        tw: [C::ZERO; N / 2],
        rev: [0; N],
    };

    pub fn init(&mut self) {
        for (k, w) in self.tw.iter_mut().enumerate() {
            // f64 for exact twiddles; this runs once.
            let a = -core::f64::consts::TAU * k as f64 / N as f64;
            *w = C {
                re: libm::cos(a) as f32,
                im: libm::sin(a) as f32,
            };
        }
        for (i, r) in self.rev.iter_mut().enumerate() {
            *r = ((i as u32).reverse_bits() >> (32 - LOG2N)) as u8;
        }
    }

    /// In-place transform of one line. The inverse is unnormalized (callers
    /// fold the 1/N² into their spectra).
    #[cfg_attr(target_os = "none", unsafe(link_section = ".rwtext.fft_line"))]
    #[inline(never)]
    pub fn line(&self, x: &mut [C; N], inverse: bool) {
        for (i, &j) in self.rev.iter().enumerate() {
            let j = j as usize;
            if i < j {
                x.swap(i, j);
            }
        }
        let sign = if inverse { -1.0 } else { 1.0 };
        let mut half = 1;
        while half < N {
            let step = N / (2 * half);
            for start in (0..N).step_by(2 * half) {
                for k in 0..half {
                    let w = self.tw[k * step];
                    let (wr, wi) = (w.re, w.im * sign);
                    let a = x[start + k];
                    let b = x[start + k + half];
                    let br = b.re * wr - b.im * wi;
                    let bi = b.re * wi + b.im * wr;
                    x[start + k] = C {
                        re: a.re + br,
                        im: a.im + bi,
                    };
                    x[start + k + half] = C {
                        re: a.re - br,
                        im: a.im - bi,
                    };
                }
            }
            half *= 2;
        }
    }

    /// In-place 2D transform: every row, then every column.
    pub fn grid(&self, g: &mut [C; N * N], inverse: bool) {
        for row in g.as_chunks_mut::<N>().0 {
            self.line(row, inverse);
        }
        let mut col = [C::ZERO; N];
        for x in 0..N {
            for y in 0..N {
                col[y] = g[y * N + x];
            }
            self.line(&mut col, inverse);
            for y in 0..N {
                g[y * N + x] = col[y];
            }
        }
    }
}
