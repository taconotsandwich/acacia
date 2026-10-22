//! A small scalar radix-2 FFT. The wave field needs only square
//! power-of-two grids, and a scalar loop gives the same bits on every
//! target, which a SIMD-dispatching library does not promise.

use std::f64::consts::TAU;
use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Complex {
    pub(crate) re: f32,
    pub(crate) im: f32,
}

impl Complex {
    pub(crate) const ZERO: Self = Self { re: 0.0, im: 0.0 };

    pub(crate) const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    /// `e^(i * angle)`.
    pub(crate) fn from_angle(angle: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self::new(cos, sin)
    }

    pub(crate) fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    /// `i * self`.
    pub(crate) fn times_i(self) -> Self {
        Self::new(-self.im, self.re)
    }

    pub(crate) fn scale(self, factor: f32) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }
}

impl Add for Complex {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }
}

impl Sub for Complex {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }
}

impl Mul for Complex {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

/// Unnormalised inverse transform of an `n` by `n` grid in place:
/// `out[y][x] = sum over (v, u) of in[v][u] * e^(2 pi i (u x + v y) / n)`.
#[derive(Debug, Clone)]
pub(crate) struct InverseFft2 {
    size: usize,
    twiddles: Vec<Complex>,
    reversed: Vec<usize>,
}

impl InverseFft2 {
    pub(crate) fn new(size: usize) -> Self {
        assert!(
            size.is_power_of_two(),
            "FFT size {size} is not a power of two"
        );
        let bits = size.trailing_zeros();
        let twiddles = (0..size / 2)
            .map(|index| {
                // In f64 so each twiddle is the correctly rounded value.
                let angle = TAU * index as f64 / size as f64;
                Complex::new(angle.cos() as f32, angle.sin() as f32)
            })
            .collect();
        let reversed = (0..size)
            .map(|index| {
                if bits == 0 {
                    0
                } else {
                    index.reverse_bits() >> (usize::BITS - bits)
                }
            })
            .collect();
        Self {
            size,
            twiddles,
            reversed,
        }
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }

    pub(crate) fn run(&self, grid: &mut [Complex]) {
        let size = self.size;
        assert_eq!(grid.len(), size * size);
        let mut column = vec![Complex::ZERO; size];
        for row in grid.chunks_exact_mut(size) {
            self.run_line(row);
        }
        for x in 0..size {
            for (y, value) in column.iter_mut().enumerate() {
                *value = grid[y * size + x];
            }
            self.run_line(&mut column);
            for (y, value) in column.iter().enumerate() {
                grid[y * size + x] = *value;
            }
        }
    }

    fn run_line(&self, line: &mut [Complex]) {
        let size = self.size;
        for (index, &target) in self.reversed.iter().enumerate() {
            if index < target {
                line.swap(index, target);
            }
        }
        let mut span = 1;
        while span < size {
            let stride = size / (2 * span);
            for start in (0..size).step_by(2 * span) {
                for offset in 0..span {
                    let twiddle = self.twiddles[offset * stride];
                    let even = line[start + offset];
                    let odd = line[start + offset + span] * twiddle;
                    line[start + offset] = even + odd;
                    line[start + offset + span] = even - odd;
                }
            }
            span *= 2;
        }
    }
}

#[cfg(test)]
#[path = "tests/fft/mod.rs"]
mod tests;
