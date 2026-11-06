//! The seeded wave field and its displacement at a moment.
//!
//! Each cascade holds one complex amplitude per wave vector of its grid,
//! drawn once from the spectrum. A moment's surface is the inverse Fourier
//! transform of those amplitudes advanced by each wave's dispersion, after
//! Tessendorf's "Simulating Ocean Water": a height field, plus the horizontal
//! displacement that pulls points towards the crests and sharpens them.

use glam::{Vec2, Vec3};

use crate::cascade::WaveCascade;
use crate::fft::{Complex, InverseFft2};
use crate::random::normal_pair;
use crate::spectrum::{WaveSpectrum, deep_water_frequency};

/// Samples per tile side of the CPU field.
pub const CPU_RESOLUTION: usize = 64;

/// Wave amplitudes drawn from a spectrum, ready to be evaluated at any time.
#[derive(Debug, Clone)]
pub struct WaveField {
    choppiness: f32,
    cascades: Vec<CascadeModes>,
    fft: InverseFft2,
}

/// One cascade's modes in FFT order: index `v * n + u` holds the wave vector
/// `2 pi (u', v') / patch_size`, where `u'` is `u` wrapped to `[-n/2, n/2)`.
#[derive(Debug, Clone)]
pub(crate) struct CascadeModes {
    pub(crate) patch_size: f32,
    pub(crate) amplitudes: Vec<Complex>,
}

/// The surface at one moment: per cascade, the displacement of each grid
/// point from where it rests.
#[derive(Debug, Clone)]
pub struct WaveFrame {
    resolution: usize,
    cascades: Vec<CascadeFrame>,
}

#[derive(Debug, Clone)]
struct CascadeFrame {
    patch_size: f32,
    /// `(dx, height, dz)` per grid point, row-major in z.
    samples: Vec<Vec3>,
}

impl WaveField {
    /// Draw a field from `spectrum` across `cascades` at
    /// [`CPU_RESOLUTION`]. The same arguments give the same field, bit for
    /// bit.
    pub fn new(
        spectrum: &WaveSpectrum,
        cascades: &[WaveCascade],
        choppiness: f32,
        seed: u64,
    ) -> Self {
        Self::with_resolution(spectrum, cascades, choppiness, seed, CPU_RESOLUTION)
    }

    /// [`Self::new`] at `resolution` samples per tile side, a power of two.
    /// A wave the coarser grid holds keeps its amplitude in the finer one.
    pub fn with_resolution(
        spectrum: &WaveSpectrum,
        cascades: &[WaveCascade],
        choppiness: f32,
        seed: u64,
        resolution: usize,
    ) -> Self {
        let cascades = cascades
            .iter()
            .enumerate()
            .map(|(index, cascade)| draw_cascade(spectrum, cascade, index as u32, seed, resolution))
            .collect();
        Self::from_modes(cascades, choppiness, resolution)
    }

    pub(crate) fn from_modes(
        cascades: Vec<CascadeModes>,
        choppiness: f32,
        resolution: usize,
    ) -> Self {
        Self {
            choppiness,
            cascades,
            fft: InverseFft2::new(resolution),
        }
    }

    pub fn resolution(&self) -> usize {
        self.fft.size()
    }

    /// The surface `time` seconds after the field's origin.
    pub fn evaluate(&self, time: f64) -> WaveFrame {
        let size = self.fft.size();
        let mut vertical = vec![Complex::ZERO; size * size];
        let mut lateral = vec![Complex::ZERO; size * size];
        let cascades = self
            .cascades
            .iter()
            .map(|modes| {
                spectra_at(modes, size, time, &mut vertical, &mut lateral);
                self.fft.run(&mut vertical);
                self.fft.run(&mut lateral);
                let samples = vertical
                    .iter()
                    .zip(&lateral)
                    .map(|(vertical, lateral)| {
                        Vec3::new(
                            self.choppiness * vertical.im,
                            vertical.re,
                            self.choppiness * lateral.re,
                        )
                    })
                    .collect();
                CascadeFrame {
                    patch_size: modes.patch_size,
                    samples,
                }
            })
            .collect();
        WaveFrame {
            resolution: size,
            cascades,
        }
    }
}

impl WaveFrame {
    /// Displacement `(dx, height, dz)` in m of the surface point that rests at
    /// `position` `(x, z)` m, summed over the cascades and interpolated
    /// bilinearly between grid points.
    pub fn displacement(&self, position: Vec2) -> Vec3 {
        self.cascades
            .iter()
            .map(|cascade| cascade.sample(position, self.resolution))
            .sum()
    }

    /// Displacement at grid point `(x, z)` of cascade `cascade`, without
    /// interpolation.
    pub fn grid_point(&self, cascade: usize, x: usize, z: usize) -> Vec3 {
        self.cascades[cascade].samples[z * self.resolution + x]
    }

    pub fn cascade_count(&self) -> usize {
        self.cascades.len()
    }

    pub fn resolution(&self) -> usize {
        self.resolution
    }
}

impl CascadeFrame {
    fn sample(&self, position: Vec2, size: usize) -> Vec3 {
        // Wrap in f64 so a position far from the origin keeps its place
        // within the tile.
        let cell = |coordinate: f32| {
            let wrapped = f64::from(coordinate).rem_euclid(f64::from(self.patch_size));
            let scaled = wrapped * size as f64 / f64::from(self.patch_size);
            let index = scaled.floor();
            ((index as usize) % size, (scaled - index) as f32)
        };
        let (x0, fx) = cell(position.x);
        let (z0, fz) = cell(position.y);
        let x1 = (x0 + 1) % size;
        let z1 = (z0 + 1) % size;
        let at = |x: usize, z: usize| self.samples[z * size + x];
        let near = at(x0, z0).lerp(at(x1, z0), fx);
        let far = at(x0, z1).lerp(at(x1, z1), fx);
        near.lerp(far, fz)
    }
}

/// Signed wave-number index of FFT bin `index` on a grid of `size`.
fn signed(index: usize, size: usize) -> i32 {
    if index < size / 2 {
        index as i32
    } else {
        index as i32 - size as i32
    }
}

/// Draw one cascade's amplitudes. A mode's complex amplitude is
/// `(a + i b) / 2 * sqrt(S(k) dk^2)` for standard normal `a` and `b`, so the
/// travelling wave it starts carries the spectrum's variance `S(k) dk^2`.
pub(crate) fn draw_cascade(
    spectrum: &WaveSpectrum,
    cascade: &WaveCascade,
    index: u32,
    seed: u64,
    size: usize,
) -> CascadeModes {
    let step = std::f32::consts::TAU / cascade.patch_size;
    let half = size / 2;
    let mut amplitudes = vec![Complex::ZERO; size * size];
    for v in 0..size {
        for u in 0..size {
            // The Nyquist row and column have no mirror partner, so a wave
            // there could not stay real; they carry nothing.
            if u == half || v == half {
                continue;
            }
            let (su, sv) = (signed(u, size), signed(v, size));
            let k = Vec2::new(su as f32, sv as f32) * step;
            if !cascade.carries(k.length()) {
                continue;
            }
            let (a, b) = normal_pair(seed, index, su, sv);
            let scale = 0.5 * (spectrum.wavenumber_density(k) * step * step).sqrt();
            amplitudes[v * size + u] = Complex::new(a * scale, b * scale);
        }
    }
    CascadeModes {
        patch_size: cascade.patch_size,
        amplitudes,
    }
}

/// Fill `vertical` with `h + i dx` and `lateral` with `dz`, in the frequency
/// domain, for `modes` at `time`. Each mode's height spectrum is
/// `A(k) e^(-i w t) + conj(A(-k)) e^(i w t)`: the wave travelling along `k`
/// plus the mirror of the one travelling against it, which keeps the height
/// real. The displacement spectra are `i k / |k|` times it.
fn spectra_at(
    modes: &CascadeModes,
    size: usize,
    time: f64,
    vertical: &mut [Complex],
    lateral: &mut [Complex],
) {
    let step = std::f32::consts::TAU / modes.patch_size;
    for v in 0..size {
        for u in 0..size {
            let index = v * size + u;
            let mirror = ((size - v) % size) * size + (size - u) % size;
            let forward = modes.amplitudes[index];
            let backward = modes.amplitudes[mirror];
            if forward == Complex::ZERO && backward == Complex::ZERO {
                vertical[index] = Complex::ZERO;
                lateral[index] = Complex::ZERO;
                continue;
            }
            let k = Vec2::new(signed(u, size) as f32, signed(v, size) as f32) * step;
            let direction = k / k.length();
            // The phase is reduced in f64 so a long-running clock keeps it exact.
            let omega = f64::from(deep_water_frequency(k.length()));
            let phase =
                Complex::from_angle((omega * time).rem_euclid(std::f64::consts::TAU) as f32);
            let height = forward * phase.conj() + backward.conj() * phase;
            let dx = height.times_i().scale(direction.x);
            let dz = height.times_i().scale(direction.y);
            vertical[index] = height + dx.times_i();
            lateral[index] = dz;
        }
    }
}

#[cfg(test)]
#[path = "tests/field/mod.rs"]
mod tests;
