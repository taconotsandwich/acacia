//! Shared helpers for exact pose bit comparison during transform writeback.

/// Compare two pose scalar arrays using exact IEEE-754 bits so `-0.0` vs
/// `0.0` updates are never skipped.
pub fn f32_slice_bits_equal<const N: usize>(a: [f32; N], b: [f32; N]) -> bool {
    a.map(f32::to_bits) == b.map(f32::to_bits)
}
