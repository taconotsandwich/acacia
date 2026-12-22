//! Deterministic SplitMix64 mixing and 24-bit uniform `f32` helpers.
//!
//! Shared by CPU simulation, procedural waves, and lightmap baking so all
//! backends agree bit-for-bit on integer-to-float mapping and 64-bit mixing.

pub(crate) const SPLITMIX64_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX64_MUL1: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX64_MUL2: u64 = 0x94D0_49BB_1331_11EB;

/// Apply the SplitMix64 finalizer to an arbitrary `u64`.
#[inline]
pub const fn split_mix64_finalize(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(SPLITMIX64_MUL1);
    z = (z ^ (z >> 27)).wrapping_mul(SPLITMIX64_MUL2);
    z ^ (z >> 31)
}

/// One SplitMix64 step: add the golden-ratio gamma and run [`split_mix64_finalize`].
#[inline]
pub const fn split_mix64(state: u64) -> u64 {
    split_mix64_finalize(state.wrapping_add(SPLITMIX64_GAMMA))
}

/// Mix two 64-bit keys using the SplitMix64 golden-ratio multiplier and finalizer.
#[inline]
pub const fn split_mix64_mix(a: u64, b: u64) -> u64 {
    split_mix64_finalize(a ^ b.wrapping_mul(SPLITMIX64_GAMMA))
}

/// Map the top 24 bits of a `u32` into `[0, 1)`.
#[inline]
pub const fn unit_f32_from_u32(bits: u32) -> f32 {
    (bits >> 8) as f32 * (1.0 / (1u32 << 24) as f32)
}

/// Map the top 24 bits of a `u64` into `(0, 1]`.
#[inline]
pub const fn unit_f32_open0_closed1(bits: u64) -> f32 {
    ((bits >> 40) as f32 + 1.0) / (1u64 << 24) as f32
}

#[cfg(test)]
#[path = "tests/random.rs"]
mod tests;
