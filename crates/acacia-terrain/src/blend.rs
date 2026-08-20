//! Height-weighted splatmap blending math (CPU mirror of
//! `terrain_fragment.wgsl::height_blend`).
//!
//! Spec the design notes §11.3, fragment-shader function. The Rust
//! port lets the spec's Phase Gate splatmap-blend regression test
//! run without a GPU and pins the algorithm so a future WGSL refactor
//! (e.g. SIMD path) cannot silently change the blend output.
//!
//! The blend favours the layer whose `height + weight` is closest to
//! the maximum among active layers, falling off smoothly inside a
//! `blend_range` band so adjacent layers cross-fade rather than
//! pop. Output weights are renormalised so they sum to `1.0`
//! whenever the input has at least one positive weight; an all-zero
//! input passes through unchanged.

/// Maximum number of active layers in a single fragment. Mirrors the
/// `array<f32, 16>` declarations in `terrain_fragment.wgsl`.
pub const MAX_LAYERS: usize = 16;

/// Soft-threshold band around the dominant `height + weight` value.
/// Layers whose combined value is within this band of the maximum
/// receive a non-zero blended weight. Matches the constant in the
/// fragment shader.
pub const BLEND_RANGE: f32 = 0.2;

/// Mirror of `height_blend` from `terrain_fragment.wgsl`.
///
/// # Inputs
///
/// - `weights`: raw splatmap weights (one byte per layer, mapped to
///   `[0.0, 1.0]`).
/// - `heights`: per-layer height bias — usually `TerrainLayer::height_scale`,
///   optionally modulated by a per-texel height map.
/// - `count`: number of active layers (`<= MAX_LAYERS`). Layers past
///   `count` are ignored.
///
/// # Output
///
/// A 16-entry array with blended weights. Entries `[0, count)` sum to
/// `1.0` when at least one input weight is positive; entries
/// `[count, MAX_LAYERS)` are always `0.0`.
///
/// # Algorithm
///
/// ```text
/// max_height = max_i (heights[i] + weights[i])           for i in 0..count
/// w'[i]      = max(heights[i] + weights[i] - max_height + BLEND_RANGE, 0) * weights[i]
/// total      = sum_i w'[i]
/// out[i]     = w'[i] / total                             if total > 0
/// out[i]     = 0                                         otherwise
/// ```
///
/// `out[i] = 0` for `i >= count` regardless.
pub fn height_blend(
    weights: &[f32; MAX_LAYERS],
    heights: &[f32; MAX_LAYERS],
    count: usize,
) -> [f32; MAX_LAYERS] {
    let mut result = [0.0f32; MAX_LAYERS];
    let count = count.min(MAX_LAYERS);
    if count == 0 {
        return result;
    }

    let mut max_height = -1.0f32;
    for i in 0..count {
        let h = heights[i] + weights[i];
        if h > max_height {
            max_height = h;
        }
    }

    let mut total = 0.0f32;
    for i in 0..count {
        let h = heights[i] + weights[i];
        let raw = (h - max_height + BLEND_RANGE).max(0.0) * weights[i];
        result[i] = raw;
        total += raw;
    }

    if total > 0.0 {
        for entry in result.iter_mut().take(count) {
            *entry /= total;
        }
    }

    result
}

#[cfg(test)]
#[path = "tests/blend/mod.rs"]
mod tests;
