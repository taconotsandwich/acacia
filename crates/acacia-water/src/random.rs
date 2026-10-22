//! Seeded normal deviates for the wave amplitudes.

/// One SplitMix64 step: a full-period mix good enough to turn a counter into
/// independent uniform bits.
fn split_mix(mut state: u64) -> u64 {
    state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    state = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    state ^ (state >> 31)
}

/// A uniform deviate in (0, 1] from 24 random bits.
fn unit(bits: u64) -> f32 {
    ((bits >> 40) as f32 + 1.0) / (1u64 << 24) as f32
}

/// Two independent standard normal deviates for one key, by Box-Muller.
///
/// Each wave mode keys its own pair from the seed and its cascade and grid
/// coordinates, so a mode's amplitude does not depend on the grid size or on
/// the order modes are visited: a finer grid of the same cascade repeats the
/// coarse grid's waves and only adds shorter ones.
pub(crate) fn normal_pair(seed: u64, cascade: u32, u: i32, v: i32) -> (f32, f32) {
    let mode = (u64::from(cascade) << 32) | (u64::from(u as u16) << 16) | u64::from(v as u16);
    let first = split_mix(split_mix(seed) ^ mode);
    let second = split_mix(first);
    let radius = (-2.0 * unit(first).ln()).sqrt();
    let (sin, cos) = (std::f32::consts::TAU * unit(second)).sin_cos();
    (radius * cos, radius * sin)
}
