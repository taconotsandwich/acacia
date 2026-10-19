//! Water surfaces: the wave spectrum and the surface it raises.
//!
//! The waves gameplay depends on are evaluated on the CPU from a seeded
//! spectrum, so a height query gives the same answer with or without a GPU
//! and at any render quality. The GPU adds only the shorter waves that are
//! drawn but never queried.

pub mod cascade;
mod fft;
pub mod field;
mod random;
pub mod spectrum;

pub use cascade::{WaveCascade, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT};
pub use field::{WaveField, WaveFrame, CPU_RESOLUTION};
pub use spectrum::{deep_water_frequency, WaveSpectrum, GRAVITY};
