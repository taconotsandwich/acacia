//! How the spectrum splits across nested repeating tiles.

use std::f32::consts::TAU;

/// One square tile of waves that repeats across the surface, carrying the
/// band of wave numbers `[min_wavenumber, max_wavenumber)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveCascade {
    /// Side of the tile, m.
    pub patch_size: f32,
    /// Smallest wave number the tile carries, rad/m.
    pub min_wavenumber: f32,
    /// Wave number where the next, finer tile takes over, rad/m.
    pub max_wavenumber: f32,
}

impl WaveCascade {
    /// Whether a wave of wave number `k` rad/m belongs to this tile.
    pub fn carries(&self, k: f32) -> bool {
        k > 0.0 && k >= self.min_wavenumber && k < self.max_wavenumber
    }
}

/// Wave numbers per tile side up to which a tile carries waves: 16 of a
/// 64-sample grid leaves four samples per shortest wave, so sampling the CPU
/// grid between its points stays close to the waves it holds.
const BAND_STEPS: f32 = 16.0;

const fn band_edge(patch_size: f32) -> f32 {
    TAU * BAND_STEPS / patch_size
}

const fn cascade(patch_size: f32, min_wavenumber: f32) -> WaveCascade {
    WaveCascade {
        patch_size,
        min_wavenumber,
        max_wavenumber: band_edge(patch_size),
    }
}

/// An open sea's tiles, each a quarter the size of the last and taking over
/// where it stops, so every wave number belongs to exactly one tile. The
/// first [`PHYSICAL_CASCADE_COUNT`] carry waves down to 6.25 m, the ones
/// floating bodies ride; the rest carry the ripples that are only drawn.
pub const OCEAN_CASCADES: [WaveCascade; 4] = [
    cascade(400.0, 0.0),
    cascade(100.0, band_edge(400.0)),
    cascade(25.0, band_edge(100.0)),
    WaveCascade {
        patch_size: 6.25,
        min_wavenumber: band_edge(25.0),
        max_wavenumber: f32::INFINITY,
    },
];

/// The leading cascades of [`OCEAN_CASCADES`] that the CPU evaluates, so
/// every height query sees them whatever the render quality.
pub const PHYSICAL_CASCADE_COUNT: usize = 2;

#[cfg(test)]
#[path = "tests/cascade/mod.rs"]
mod tests;
