//! CPU heightmap and splatmap sampling helpers.
//!
//! Spec the design notes section 12 ("C# API") lists `SampleHeight`,
//! `SampleNormal`, `SampleSplat`, and a `Raycast` as the runtime
//! queries the C# wrapper exposes. This module implements the
//! Rust-side primitives those wrappers will call into.
//!
//! Slice 3 lands the pure-data sampling functions:
//!
//! - [`sample_height_bilinear`]: bilinear interpolation of a heightmap
//!   blob at any normalised UV in `[0, 1]`. Works for both
//!   [`HeightmapFormat::R16Unorm`] (mapped through `height_range`) and
//!   [`HeightmapFormat::R32Float`] (raw).
//! - [`sample_normal_central_difference`]: surface normal computed
//!   from a heightmap's central-difference gradient at a vertex.
//!
//! The Phase Gate "heightmap interpolation is within bounds" property
//! targets [`sample_height_bilinear`] directly — for any UV in `[0, 1]`
//! and any `height_range`, the returned value is clamped to
//! `[min_height, max_height]`.

use glam::Vec3;

use crate::data::HeightmapFormat;

/// Bilinear-sample a heightmap blob at the given normalised UV.
///
/// `uv` is clamped to `[0.0, 1.0]` before sampling so callers passing
/// out-of-range values (rounding noise at tile boundaries, e.g.) get
/// edge-clamped samples instead of an out-of-bounds read.
///
/// Returns the sampled height in world units:
/// - [`HeightmapFormat::R16Unorm`]: `min_height + (sample / 65535) * (max - min)`
/// - [`HeightmapFormat::R32Float`]: raw float bits at the sample
///
/// `resolution` is vertices per edge (must equal `sqrt(texel_count)`).
/// Returns `min_height` for invalid configurations (zero resolution or
/// undersized payload) rather than panicking — the binary loader
/// already validates these but the runtime path stays defensive.
pub fn sample_height_bilinear(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    uv: (f32, f32),
) -> f32 {
    if resolution == 0 {
        return height_range.0;
    }
    let expected_texels = (resolution as usize).saturating_mul(resolution as usize);
    let bpt = format.bytes_per_texel();
    if heightmap.len() < expected_texels.saturating_mul(bpt) {
        return height_range.0;
    }

    let (u, v) = (uv.0.clamp(0.0, 1.0), uv.1.clamp(0.0, 1.0));
    // Spec uses (resolution - 1) as the divisor so UV (1, 1) lands on
    // the last vertex, not past it.
    let max_index = (resolution - 1) as f32;
    let fx = u * max_index;
    let fy = v * max_index;
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(resolution - 1);
    let y1 = (y0 + 1).min(resolution - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let h00 = read_texel(heightmap, format, resolution, x0, y0, height_range);
    let h10 = read_texel(heightmap, format, resolution, x1, y0, height_range);
    let h01 = read_texel(heightmap, format, resolution, x0, y1, height_range);
    let h11 = read_texel(heightmap, format, resolution, x1, y1, height_range);

    let top = lerp(h00, h10, tx);
    let bottom = lerp(h01, h11, tx);
    let blended = lerp(top, bottom, ty);

    // Clamp the final blend to the declared height range. For R16
    // values this is redundant (every sample is already in-range), but
    // for R32Float it enforces the contract regardless of the payload
    // bytes — the property test relies on this.
    blended.clamp(height_range.0, height_range.1)
}

/// Sample a heightmap texel directly (no interpolation).
///
/// Returns the heightmap value in world units. Out-of-range coords
/// are clamped to the edge per
/// [`sample_height_bilinear`]'s convention.
pub fn sample_height_nearest(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    x: u32,
    y: u32,
) -> f32 {
    if resolution == 0 {
        return height_range.0;
    }
    let cx = x.min(resolution - 1);
    let cy = y.min(resolution - 1);
    read_texel(heightmap, format, resolution, cx, cy, height_range)
}

/// Compute a surface normal at vertex `(x, y)` from the heightmap's
/// central-difference gradient. Edge vertices use a one-sided
/// difference. `tile_world_size` is the tile's full extent in metres
/// (e.g. `256.0`) so the gradient is in world units.
pub fn sample_normal_central_difference(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    tile_world_size: f32,
    x: u32,
    y: u32,
) -> Vec3 {
    if resolution <= 1 || tile_world_size <= 0.0 {
        return Vec3::Y;
    }
    let texel_size = tile_world_size / (resolution - 1) as f32;
    let sample = |x: u32, y: u32| -> f32 {
        sample_height_nearest(heightmap, format, resolution, height_range, x, y)
    };
    // Central difference in X. Edge vertices use one-sided differences
    // so the formula stays defined at the boundary.
    let dh_dx = if x == 0 {
        (sample(1, y) - sample(0, y)) / texel_size
    } else if x == resolution - 1 {
        (sample(resolution - 1, y) - sample(resolution - 2, y)) / texel_size
    } else {
        (sample(x + 1, y) - sample(x - 1, y)) / (2.0 * texel_size)
    };
    let dh_dz = if y == 0 {
        (sample(x, 1) - sample(x, 0)) / texel_size
    } else if y == resolution - 1 {
        (sample(x, resolution - 1) - sample(x, resolution - 2)) / texel_size
    } else {
        (sample(x, y + 1) - sample(x, y - 1)) / (2.0 * texel_size)
    };
    Vec3::new(-dh_dx, 1.0, -dh_dz).normalize_or_zero()
}

fn read_texel(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    x: u32,
    y: u32,
    height_range: (f32, f32),
) -> f32 {
    let idx = (y as usize) * (resolution as usize) + (x as usize);
    match format {
        HeightmapFormat::R16Unorm => {
            let byte_idx = idx * 2;
            let raw = u16::from_le_bytes([heightmap[byte_idx], heightmap[byte_idx + 1]]);
            let normalised = raw as f32 / u16::MAX as f32;
            height_range.0 + normalised * (height_range.1 - height_range.0)
        }
        HeightmapFormat::R32Float => {
            let byte_idx = idx * 4;
            f32::from_le_bytes([
                heightmap[byte_idx],
                heightmap[byte_idx + 1],
                heightmap[byte_idx + 2],
                heightmap[byte_idx + 3],
            ])
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn build_r16_heightmap(resolution: u32, value: u16) -> Vec<u8> {
        let count = (resolution * resolution) as usize;
        let mut out = Vec::with_capacity(count * 2);
        for _ in 0..count {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    fn build_r32_heightmap(resolution: u32, value: f32) -> Vec<u8> {
        let count = (resolution * resolution) as usize;
        let mut out = Vec::with_capacity(count * 4);
        for _ in 0..count {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn r16_flat_terrain_returns_min_height_at_zero_sample() {
        let map = build_r16_heightmap(4, 0);
        let h = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            4,
            (-50.0, 500.0),
            (0.5, 0.5),
        );
        assert!((h - -50.0).abs() < 0.01, "got {h}");
    }

    #[test]
    fn r16_flat_terrain_returns_max_height_at_full_sample() {
        let map = build_r16_heightmap(4, u16::MAX);
        let h = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            4,
            (-50.0, 500.0),
            (0.5, 0.5),
        );
        assert!((h - 500.0).abs() < 0.01, "got {h}");
    }

    #[test]
    fn r32_returns_raw_value_clamped_to_range() {
        let map = build_r32_heightmap(4, 123.0);
        let h = sample_height_bilinear(
            &map,
            HeightmapFormat::R32Float,
            4,
            (-50.0, 500.0),
            (0.5, 0.5),
        );
        assert!((h - 123.0).abs() < 0.01);
    }

    #[test]
    fn out_of_range_uv_clamps_to_edge() {
        let map = build_r16_heightmap(4, u16::MAX);
        let h_neg = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            4,
            (-50.0, 500.0),
            (-1.0, -1.0),
        );
        let h_big = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            4,
            (-50.0, 500.0),
            (2.0, 2.0),
        );
        assert!((h_neg - 500.0).abs() < 0.01);
        assert!((h_big - 500.0).abs() < 0.01);
    }

    #[test]
    fn undersized_heightmap_returns_min_height() {
        let h = sample_height_bilinear(
            &[0u8],
            HeightmapFormat::R16Unorm,
            4,
            (-50.0, 500.0),
            (0.5, 0.5),
        );
        assert_eq!(h, -50.0);
    }

    #[test]
    fn zero_resolution_returns_min_height() {
        let h = sample_height_bilinear(
            &[],
            HeightmapFormat::R16Unorm,
            0,
            (-50.0, 500.0),
            (0.5, 0.5),
        );
        assert_eq!(h, -50.0);
    }

    // Phase Gate property (spec §15 line 1817-1819): for any UV in
    // [0, 1] and any height_range, the sampled value is clamped to
    // [min_height, max_height].
    proptest! {
        #[test]
        fn r16_sample_is_always_within_height_range(
            min in -1000.0f32..1000.0,
            range in 0.1f32..10_000.0,
            raw_value in any::<u16>(),
            u in 0.0f32..=1.0,
            v in 0.0f32..=1.0,
        ) {
            let max = min + range;
            let map = build_r16_heightmap(8, raw_value);
            let h = sample_height_bilinear(
                &map,
                HeightmapFormat::R16Unorm,
                8,
                (min, max),
                (u, v),
            );
            prop_assert!(h >= min - 1e-3 && h <= max + 1e-3, "got {h}, range [{min}, {max}]");
        }

        /// R32 path also clamps despite the heightmap not being
        /// pre-normalised. Catches a regression where the clamp at
        /// the end of `sample_height_bilinear` is accidentally dropped.
        #[test]
        fn r32_sample_is_always_within_height_range(
            min in -1000.0f32..1000.0,
            range in 0.1f32..1000.0,
            raw_value in -100_000.0f32..100_000.0,
            u in 0.0f32..=1.0,
            v in 0.0f32..=1.0,
        ) {
            let max = min + range;
            let map = build_r32_heightmap(8, raw_value);
            let h = sample_height_bilinear(
                &map,
                HeightmapFormat::R32Float,
                8,
                (min, max),
                (u, v),
            );
            prop_assert!(h >= min - 1e-3 && h <= max + 1e-3, "got {h}, range [{min}, {max}]");
        }
    }

    #[test]
    fn nearest_returns_value_at_clamped_coord() {
        let mut map = build_r16_heightmap(4, 0);
        // Patch vertex (2, 1) to u16::MAX.
        let idx = (4 + 2) * 2;
        map[idx..idx + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        let h = sample_height_nearest(&map, HeightmapFormat::R16Unorm, 4, (-50.0, 500.0), 2, 1);
        assert!((h - 500.0).abs() < 0.01);
    }

    #[test]
    fn normal_on_flat_terrain_is_straight_up() {
        let map = build_r16_heightmap(8, 1234);
        let n = sample_normal_central_difference(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            256.0,
            3,
            3,
        );
        assert!((n.y - 1.0).abs() < 1e-4, "got {n:?}");
        assert!(n.x.abs() < 1e-4);
        assert!(n.z.abs() < 1e-4);
    }

    #[test]
    fn normal_on_ramp_tilts_against_gradient() {
        // Build a heightmap rising in +x: each column gets a higher
        // u16 value. Normal should tilt in -x.
        let res: u32 = 8;
        let mut map = Vec::with_capacity((res * res) as usize * 2);
        for _ in 0..res {
            for x in 0..res {
                let step = (u16::MAX as u32 / (res - 1)) as u16;
                let v = (x as u16).saturating_mul(step);
                map.extend_from_slice(&v.to_le_bytes());
            }
        }
        let n = sample_normal_central_difference(
            &map,
            HeightmapFormat::R16Unorm,
            res,
            (0.0, 100.0),
            256.0,
            3,
            3,
        );
        assert!(n.x < 0.0, "expected -x tilt, got {n:?}");
        assert!(n.y > 0.0);
        assert!(n.z.abs() < 1e-4);
    }
}
