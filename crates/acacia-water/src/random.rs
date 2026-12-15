//! Seeded normal deviates for the wave amplitudes.

use acacia_core::random::{split_mix64, unit_f32_open0_closed1};

/// Two independent standard normal deviates for one key, by Box-Muller.
///
/// Each wave mode keys its own pair from the seed and its cascade and grid
/// coordinates, so a mode's amplitude does not depend on the grid size or on
/// the order modes are visited: a finer grid of the same cascade repeats the
/// coarse grid's waves and only adds shorter ones.
pub(crate) fn normal_pair(seed: u64, cascade: u32, u: i32, v: i32) -> (f32, f32) {
    let mode = (u64::from(cascade) << 32) | (u64::from(u as u16) << 16) | u64::from(v as u16);
    let first = split_mix64(split_mix64(seed) ^ mode);
    let second = split_mix64(first);
    let radius = (-2.0_f32 * unit_f32_open0_closed1(first).ln()).sqrt();
    let (sin, cos) = (std::f32::consts::TAU * unit_f32_open0_closed1(second)).sin_cos();
    (radius * cos, radius * sin)
}

#[cfg(test)]
#[path = "tests/random/mod.rs"]
mod tests;
