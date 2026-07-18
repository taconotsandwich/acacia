use super::*;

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

/// Hole-aware variant of [`sample_height_bilinear`]. Returns `None`
/// when any of the four bilinear corner vertices is flagged as a hole.
///
/// When `hole_mask` is `None`, this delegates to
/// [`sample_height_bilinear`]. When the mask's resolution does not
/// match `resolution`, the function returns `None` rather than risk
/// an out-of-bounds index.
pub fn try_sample_height_with_holes(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    uv: (f32, f32),
    hole_mask: Option<&HoleMask>,
) -> Option<f32> {
    let Some(mask) = hole_mask else {
        return Some(sample_height_bilinear(
            heightmap,
            format,
            resolution,
            height_range,
            uv,
        ));
    };
    if mask.resolution() != resolution {
        return None;
    }
    if resolution == 0 {
        return None;
    }

    let (u, v) = (uv.0.clamp(0.0, 1.0), uv.1.clamp(0.0, 1.0));
    let max_index = (resolution - 1) as f32;
    let fx = u * max_index;
    let fy = v * max_index;
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(resolution - 1);
    let y1 = (y0 + 1).min(resolution - 1);

    // Indices are bounded by `min(resolution - 1)` above and the
    // mask's resolution matches `resolution` (checked at the top of
    // this function), so `is_hole` cannot fail. `expect` makes the
    // contract explicit — a future refactor that violates it should
    // panic, not silently report "hole".
    let probe = |x: u32, y: u32| -> bool {
        mask.is_hole(x, y)
            .expect("hole-mask index is bounded by resolution")
    };
    // Any corner hole makes the filtered sample unavailable so
    // gameplay queries cannot interpolate onto a missing surface.
    let any_hole = probe(x0, y0) || probe(x1, y0) || probe(x0, y1) || probe(x1, y1);
    if any_hole {
        return None;
    }

    Some(sample_height_bilinear(
        heightmap,
        format,
        resolution,
        height_range,
        uv,
    ))
}
