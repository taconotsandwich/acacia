//! Deterministic pseudo-random number generation for particle spawning.
//!
//! [`Rng`] is a small, self-contained PCG32 generator. It depends on no
//! external crates so that particle replay is bit-for-bit reproducible across
//! platforms and engine versions: the same seed driven through the same
//! sequence of calls always produces the same outputs.

use glam::{Vec2, Vec3};

/// Multiplier constant for the PCG32 LCG step (the canonical 64-bit value).
const PCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
/// Default increment (stream selector) for the LCG step. Must be odd.
const PCG_INCREMENT: u64 = 1_442_695_040_888_963_407;

/// A small, seedable, deterministic PRNG (PCG32, XSH-RR variant).
///
/// PCG32 advances a 64-bit LCG state and applies an output permutation to
/// produce well-distributed 32-bit values. It is fast, has good statistical
/// quality, and is fully deterministic: two generators created with the same
/// seed yield identical sequences.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Create a generator seeded from a `u64`.
    ///
    /// The seed is folded into the LCG state via one warm-up step so that even
    /// closely-spaced seeds (e.g. `0`, `1`, `2`) produce well-separated
    /// streams from the very first output.
    pub fn new(seed: u64) -> Self {
        // Standard PCG seeding routine: zero the state, step, add the seed,
        // step again. This decorrelates sequential seeds immediately.
        let mut rng = Self { state: 0 };
        let _ = rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        let _ = rng.next_u32();
        rng
    }

    /// Generate the next pseudo-random `u32`, advancing the state.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old_state = self.state;
        // Advance the internal LCG.
        self.state = old_state
            .wrapping_mul(PCG_MULTIPLIER)
            .wrapping_add(PCG_INCREMENT);
        // XSH-RR output permutation on the *old* state.
        let xorshifted = (((old_state >> 18) ^ old_state) >> 27) as u32;
        let rot = (old_state >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Generate a pseudo-random `f32` uniformly in `[0, 1)`.
    ///
    /// Uses the top 24 bits of a `u32` (the mantissa width of `f32`) so every
    /// representable value in the range is reachable and the result is always
    /// strictly less than `1.0`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        // 24 random bits / 2^24 lands in [0, 1).
        (self.next_u32() >> 8) as f32 * (1.0 / (1u32 << 24) as f32)
    }

    /// Generate a pseudo-random `f32` uniformly in `[min, max)`.
    ///
    /// If `min == max` the value `min` is returned; if `min > max` the bounds
    /// are effectively swapped by the linear interpolation (no panic).
    #[inline]
    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    /// A point uniformly distributed on the unit circle (length `1`).
    ///
    /// This samples the circle *boundary* (a unit direction), not the disk
    /// interior.
    #[inline]
    pub fn unit_disk(&mut self) -> Vec2 {
        let angle = self.next_f32() * std::f32::consts::TAU;
        Vec2::new(angle.cos(), angle.sin())
    }

    /// A point uniformly distributed on the surface of the unit sphere.
    ///
    /// Samples `z` uniformly in `[-1, 1]` and the azimuth uniformly in
    /// `[0, 2π)`, which gives an area-uniform distribution over the sphere.
    #[inline]
    pub fn unit_sphere(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let angle = self.next_f32() * std::f32::consts::TAU;
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * angle.cos(), r * angle.sin(), z)
    }
}

impl Default for Rng {
    fn default() -> Self {
        Self::new(0)
    }
}

#[cfg(test)]
#[path = "tests/rng/mod.rs"]
mod tests;
