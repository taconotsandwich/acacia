//! Sculpt tools that modify a tile's heightmap.
//!
//! Spec the design notes §8 "Sculpt Tools". Each tool implements
//! [`TerrainTool`] and uses [`TerrainBrush`] to compute a per-texel
//! intensity, which it folds into a height delta. The tool mutates
//! the tile's `heightmap` bytes in-place and returns the affected
//! [`TexelRect`] so the upload system can do a partial GPU write.
//!
//! Tools landed here:
//!
//! - [`RaiseTool`]: `height += strength * intensity * dt`
//! - [`LowerTool`]: `height -= strength * intensity * dt`
//! - [`SmoothTool`]: pulls each vertex toward the average of its
//!   eight neighbours, weighted by intensity.
//! - [`FlattenTool`]: pulls each vertex toward a target height
//!   sampled at the cursor's hit point.
//!
//! Stamp and Noise (spec table) are deferred — they need authoring
//! assets (heightmap stamp texture) or a noise primitive that does
//! not yet live in the crate.

use glam::{UVec2, Vec2, Vec3};

use crate::authoring::brush::TerrainBrush;
use crate::components::TexelRect;
use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
use crate::query::sample_height_nearest;

/// Common trait for all sculpt/paint/hole tools. Spec §8
/// "TerrainTool Trait".
///
/// `apply` returns the rectangle of texels the tool actually
/// modified, so the upload system can do a partial `write_texture`.
/// `None` means the tool was a no-op (e.g. the cursor was outside
/// the tile or the brush radius is zero).
pub trait TerrainTool {
    /// Display name shown in the editor toolbar.
    fn name(&self) -> &str;

    /// Icon asset path for the toolbar button.
    fn icon(&self) -> &str;

    /// Apply a single tick of the tool. `hit_point` is the world
    /// position the cursor raycast hit on the terrain surface.
    /// `dt` is the frame delta in seconds (used to scale the brush
    /// strength so strokes are frame-rate independent).
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect>;

    /// Called when the mouse button is released. Used by undo to
    /// finalise the stroke snapshot.
    fn finish_stroke(&self) {}
}

/// Raise the heightmap by `strength * intensity * dt` per texel.
#[derive(Debug, Clone, Copy, Default)]
pub struct RaiseTool;

impl TerrainTool for RaiseTool {
    fn name(&self) -> &str {
        "Raise"
    }
    fn icon(&self) -> &str {
        "icons/terrain/raise.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect> {
        apply_height_delta(brush, hit_point, tile_data, terrain, dt, 1.0)
    }
}

/// Inverse of [`RaiseTool`] — subtracts height.
#[derive(Debug, Clone, Copy, Default)]
pub struct LowerTool;

impl TerrainTool for LowerTool {
    fn name(&self) -> &str {
        "Lower"
    }
    fn icon(&self) -> &str {
        "icons/terrain/lower.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect> {
        apply_height_delta(brush, hit_point, tile_data, terrain, dt, -1.0)
    }
}

/// Pulls each vertex toward the average of its 8 immediate
/// neighbours. Strength controls how far the pull goes per tick;
/// `1.0 * dt` blends fully toward the average over one second of
/// continuous painting.
#[derive(Debug, Clone, Copy, Default)]
pub struct SmoothTool;

impl TerrainTool for SmoothTool {
    fn name(&self) -> &str {
        "Smooth"
    }
    fn icon(&self) -> &str {
        "icons/terrain/smooth.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect> {
        if !dt.is_finite() || dt < 0.0 {
            return None;
        }
        let resolution = terrain.heightmap_resolution;
        let format = terrain.heightmap_format;
        let height_range = terrain.height_range;
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let blend = (brush.strength * dt).clamp(0.0, 1.0);
        if blend == 0.0 {
            return None;
        }
        // Snapshot ONLY the brush region (plus a 1-texel skirt for
        // neighbour reads) instead of the entire tile. A 1025x1025
        // R32Float tile is 4 MiB; a 16x16 sculpt stroke needs ~1 KiB
        // — the old `tile_data.heightmap.clone()` allocated and freed
        // 4 MiB per frame.
        //
        // The skirt expands by 1 on every side so the neighbour
        // average inside the region can still read across the
        // boundary. Texels outside the skirt fall back to direct
        // reads from `tile_data.heightmap` (read-only — the writes
        // never cross the region).
        // The skirt is `region` expanded by 1 on every side and
        // clipped to the grid. Every neighbour the smooth filter
        // needs (each texel inside `region` reads its 8 immediate
        // neighbours, which all lie in `skirt`) is covered, so the
        // cropped snapshot is self-contained — no fallback to the
        // live heightmap is needed and no borrow conflicts arise.
        let skirt = expand_region_by_one(&region, resolution);
        let snapshot = crate::authoring::undo::crop_heightmap(
            &tile_data.heightmap,
            resolution,
            skirt,
            format.bytes_per_texel(),
        );
        for_each_texel_in_region(
            brush,
            hit_point,
            tile_data.coord,
            terrain,
            &region,
            |x, y, intensity| {
                let mut sum = 0.0f32;
                let mut count = 0u32;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = (x as i32) + dx;
                        let ny = (y as i32) + dy;
                        if nx < (skirt.x as i32)
                            || ny < (skirt.y as i32)
                            || nx >= (skirt.x_end() as i32)
                            || ny >= (skirt.y_end() as i32)
                        {
                            // Grid edge — neighbour outside the
                            // snapshot. The inner-region texels are
                            // always at least 1 in from the
                            // expanded skirt, so this branch only
                            // fires when `region` already touched
                            // the tile edge (skirt couldn't expand).
                            continue;
                        }
                        let local_x = (nx as u32) - skirt.x;
                        let local_y = (ny as u32) - skirt.y;
                        sum += sample_height_nearest(
                            &snapshot,
                            format,
                            skirt.width,
                            height_range,
                            local_x,
                            local_y,
                        );
                        count += 1;
                    }
                }
                if count == 0 {
                    return;
                }
                let average = sum / count as f32;
                let current = sample_height_nearest(
                    &snapshot,
                    format,
                    skirt.width,
                    height_range,
                    x - skirt.x,
                    y - skirt.y,
                );
                let target = current + (average - current) * blend * intensity;
                write_height(
                    &mut tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                    target,
                );
            },
        );
        Some(region)
    }
}

/// Expand `region` by one texel on every side, clipped to the
/// `resolution × resolution` grid. Used by `SmoothTool` to read
/// neighbours just outside the modified rectangle.
fn expand_region_by_one(region: &TexelRect, resolution: u32) -> TexelRect {
    if region.is_empty() {
        return *region;
    }
    let x0 = region.x.saturating_sub(1);
    let y0 = region.y.saturating_sub(1);
    let x1 = region.x_end().saturating_add(1).min(resolution);
    let y1 = region.y_end().saturating_add(1).min(resolution);
    TexelRect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Pulls each vertex toward a target height sampled at the hit
/// point. Useful for flattening a plateau.
#[derive(Debug, Clone, Copy, Default)]
pub struct FlattenTool;

impl TerrainTool for FlattenTool {
    fn name(&self) -> &str {
        "Flatten"
    }
    fn icon(&self) -> &str {
        "icons/terrain/flatten.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect> {
        if !dt.is_finite() || dt < 0.0 || !hit_point.y.is_finite() {
            return None;
        }
        let resolution = terrain.heightmap_resolution;
        let format = terrain.heightmap_format;
        let height_range = terrain.height_range;
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let blend = (brush.strength * dt).clamp(0.0, 1.0);
        if blend == 0.0 {
            return None;
        }
        // Sample the target height at the hit-point texel.
        let target = hit_point.y.clamp(height_range.0, height_range.1);
        for_each_texel_in_region(
            brush,
            hit_point,
            tile_data.coord,
            terrain,
            &region,
            |x, y, intensity| {
                let current = sample_height_nearest(
                    &tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                );
                let next = current + (target - current) * blend * intensity;
                write_height(
                    &mut tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                    next,
                );
            },
        );
        Some(region)
    }
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn apply_height_delta(
    brush: &TerrainBrush,
    hit_point: Vec3,
    tile_data: &mut TerrainTileData,
    terrain: &TerrainData,
    dt: f32,
    sign: f32,
) -> Option<TexelRect> {
    // Reject negative or non-finite `dt`. A negative `dt` would
    // reverse Raise into Lower (and vice versa) silently — the
    // schedule must never feed back a negative time delta but the
    // tool stays defensive against it.
    if !dt.is_finite() || dt < 0.0 {
        return None;
    }
    let resolution = terrain.heightmap_resolution;
    let format = terrain.heightmap_format;
    let height_range = terrain.height_range;
    let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
    let scale = brush.strength * dt * sign;
    if scale == 0.0 {
        return None;
    }
    // Convert the per-tick height delta from "max height range per
    // second" into world units. Spec §8 "Sculpt Tools" defines
    // `height += strength * falloff * dt`. The Rust path scales
    // additionally by `(max - min)` so a terrain configured for
    // (0, 1000 m) does not move 1000x faster than one for (0, 1 m)
    // at the same strength — the unit user-facing strength always
    // means "fraction of the terrain's height range per second".
    let world_per_unit = height_range.1 - height_range.0;
    let delta_unit = scale * world_per_unit;
    for_each_texel_in_region(
        brush,
        hit_point,
        tile_data.coord,
        terrain,
        &region,
        |x, y, intensity| {
            let current =
                sample_height_nearest(&tile_data.heightmap, format, resolution, height_range, x, y);
            let next = current + delta_unit * intensity;
            write_height(
                &mut tile_data.heightmap,
                format,
                resolution,
                height_range,
                x,
                y,
                next,
            );
        },
    );
    Some(region)
}

/// Compute the texel-space rectangle the brush footprint covers
/// inside the given tile. Returns `None` when the brush does not
/// overlap the tile, including the cases where `hit_point` contains
/// a non-finite component (a NaN cursor would otherwise produce a
/// 1-pixel sliver at the tile origin via the implementation-defined
/// `NaN as i32` cast).
pub fn brush_texel_rect(
    brush: &TerrainBrush,
    hit_point: Vec3,
    tile_coord: UVec2,
    terrain: &TerrainData,
) -> Option<TexelRect> {
    if brush.radius <= 0.0
        || !brush.radius.is_finite()
        || terrain.tile_world_size <= 0.0
        || !terrain.tile_world_size.is_finite()
        || terrain.heightmap_resolution == 0
    {
        return None;
    }
    if !hit_point.x.is_finite() || !hit_point.z.is_finite() {
        return None;
    }
    let tile_origin_world = Vec2::new(
        tile_coord.x as f32 * terrain.tile_world_size,
        tile_coord.y as f32 * terrain.tile_world_size,
    );
    let local = Vec2::new(hit_point.x, hit_point.z) - tile_origin_world;
    let texel_size =
        terrain.tile_world_size / (terrain.heightmap_resolution.saturating_sub(1)).max(1) as f32;
    if texel_size <= 0.0 || !texel_size.is_finite() {
        return None;
    }
    // `+ 1` slack: round-up to a texel boundary plus one extra row
    // so a brush whose circumscribed rectangle lands on a fractional
    // texel offset still covers every vertex its falloff would touch.
    // Without the slack, the corner vertices of a brush whose radius
    // is an exact integer multiple of `texel_size` are missed by 1.
    let half_extent_texels = (brush.radius / texel_size).ceil() as i32 + 1;
    let centre_texel_x = (local.x / texel_size).floor() as i32;
    let centre_texel_y = (local.y / texel_size).floor() as i32;
    let x0 = (centre_texel_x - half_extent_texels).max(0) as u32;
    let y0 = (centre_texel_y - half_extent_texels).max(0) as u32;
    let x1 = (centre_texel_x + half_extent_texels)
        .max(0)
        .min(terrain.heightmap_resolution as i32) as u32;
    let y1 = (centre_texel_y + half_extent_texels)
        .max(0)
        .min(terrain.heightmap_resolution as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(TexelRect::new(x0, y0, x1 - x0, y1 - y0))
}

/// Iterate over every texel in `region`, invoking the callback with
/// the per-texel brush intensity (already clamped to `[0, 1]`).
/// Texels where the brush intensity is zero are skipped.
fn for_each_texel_in_region(
    brush: &TerrainBrush,
    hit_point: Vec3,
    tile_coord: UVec2,
    terrain: &TerrainData,
    region: &TexelRect,
    mut f: impl FnMut(u32, u32, f32),
) {
    let tile_origin = Vec2::new(
        tile_coord.x as f32 * terrain.tile_world_size,
        tile_coord.y as f32 * terrain.tile_world_size,
    );
    let texel_size =
        terrain.tile_world_size / (terrain.heightmap_resolution.saturating_sub(1)).max(1) as f32;
    if texel_size <= 0.0 {
        return;
    }
    let hit_xz = Vec2::new(hit_point.x, hit_point.z);
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let world = tile_origin + Vec2::new(x as f32 * texel_size, y as f32 * texel_size);
            let intensity = brush.intensity_at(world - hit_xz);
            if intensity <= 0.0 {
                continue;
            }
            f(x, y, intensity);
        }
    }
}

/// Write `height` into the heightmap at `(x, y)`, clamping to
/// `height_range`. No-op when the index is out of bounds.
fn write_height(
    heightmap: &mut [u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    x: u32,
    y: u32,
    height: f32,
) {
    if resolution == 0 || x >= resolution || y >= resolution {
        return;
    }
    let clamped = height.clamp(height_range.0, height_range.1);
    let idx = (y as usize) * (resolution as usize) + (x as usize);
    match format {
        HeightmapFormat::R16Unorm => {
            let byte_idx = idx * 2;
            if byte_idx + 2 > heightmap.len() {
                return;
            }
            let span = (height_range.1 - height_range.0).max(f32::EPSILON);
            let normalised = ((clamped - height_range.0) / span).clamp(0.0, 1.0);
            let raw = (normalised * u16::MAX as f32).round() as u16;
            heightmap[byte_idx..byte_idx + 2].copy_from_slice(&raw.to_le_bytes());
        }
        HeightmapFormat::R32Float => {
            let byte_idx = idx * 4;
            if byte_idx + 4 > heightmap.len() {
                return;
            }
            heightmap[byte_idx..byte_idx + 4].copy_from_slice(&clamped.to_le_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authoring::brush::{BrushFalloff, BrushShape};
    use crate::hole_mask::HoleMask;

    fn flat_tile(resolution: u32, raw_value: u16) -> TerrainTileData {
        let count = (resolution * resolution) as usize;
        let mut heightmap = Vec::with_capacity(count * 2);
        for _ in 0..count {
            heightmap.extend_from_slice(&raw_value.to_le_bytes());
        }
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap,
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
        }
    }

    fn terrain(resolution: u32) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    fn unit_brush(radius: f32) -> TerrainBrush {
        TerrainBrush {
            radius,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Circle,
        }
    }

    #[test]
    fn raise_tool_increases_heights_inside_brush() {
        let mut tile = flat_tile(33, u16::MAX / 2);
        let terrain = terrain(33);
        // hit_point at tile centre (32, 32) on XZ plane.
        let rect = RaiseTool
            .apply(
                &unit_brush(8.0),
                Vec3::new(32.0, 5.0, 32.0),
                &mut tile,
                &terrain,
                0.1,
            )
            .expect("raise should affect the tile");
        assert!(!rect.is_empty());
        // Centre texel should have moved up.
        let centre = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            terrain.heightmap_resolution,
            terrain.height_range,
            16,
            16,
        );
        assert!(centre > 5.0, "expected raise, got {centre}");
    }

    #[test]
    fn raise_tool_clamps_to_height_range() {
        let mut tile = flat_tile(17, u16::MAX);
        let terrain = terrain(17);
        // Already at max; further raise must clamp, not overflow.
        RaiseTool.apply(
            &unit_brush(64.0),
            Vec3::new(32.0, 100.0, 32.0),
            &mut tile,
            &terrain,
            1.0,
        );
        for i in 0..tile.heightmap.len() / 2 {
            let raw = u16::from_le_bytes([tile.heightmap[i * 2], tile.heightmap[i * 2 + 1]]);
            assert_eq!(raw, u16::MAX, "texel {i} overflowed the max");
        }
    }

    #[test]
    fn lower_tool_decreases_heights_inside_brush() {
        let mut tile = flat_tile(17, u16::MAX / 2);
        let terrain = terrain(17);
        LowerTool.apply(
            &unit_brush(8.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.1,
        );
        let centre = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            terrain.heightmap_resolution,
            terrain.height_range,
            8,
            8,
        );
        assert!(centre < 5.0, "expected lower, got {centre}");
    }

    #[test]
    fn lower_tool_clamps_to_min_height() {
        let mut tile = flat_tile(17, 0);
        let terrain = terrain(17);
        LowerTool.apply(
            &unit_brush(64.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            1.0,
        );
        for i in 0..tile.heightmap.len() / 2 {
            let raw = u16::from_le_bytes([tile.heightmap[i * 2], tile.heightmap[i * 2 + 1]]);
            assert_eq!(raw, 0, "texel {i} went below the min");
        }
    }

    #[test]
    fn raise_returns_none_when_brush_outside_tile() {
        let mut tile = flat_tile(17, u16::MAX / 2);
        let terrain = terrain(17);
        // Hit point far outside the (0, 0) tile.
        let result = RaiseTool.apply(
            &unit_brush(1.0),
            Vec3::new(10_000.0, 0.0, 10_000.0),
            &mut tile,
            &terrain,
            0.1,
        );
        assert!(result.is_none());
    }

    #[test]
    fn raise_with_zero_dt_is_noop() {
        let mut tile = flat_tile(17, 32768);
        let original = tile.heightmap.clone();
        let terrain = terrain(17);
        let result = RaiseTool.apply(
            &unit_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.0,
        );
        assert!(result.is_none());
        assert_eq!(tile.heightmap, original);
    }

    #[test]
    fn raise_with_zero_radius_is_noop() {
        let mut tile = flat_tile(17, 32768);
        let original = tile.heightmap.clone();
        let terrain = terrain(17);
        let result = RaiseTool.apply(
            &TerrainBrush {
                radius: 0.0,
                falloff: BrushFalloff::Constant,
                strength: 1.0,
                shape: BrushShape::Circle,
            },
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.1,
        );
        assert!(result.is_none());
        assert_eq!(tile.heightmap, original);
    }

    #[test]
    fn smooth_tool_reduces_spike_variance() {
        // Build a "spike" — one tall vertex on a flat tile. Smooth
        // should lower the spike and raise its neighbours.
        let mut tile = flat_tile(9, u16::MAX / 4);
        let terrain = terrain(9);
        // Patch (4, 4) to max value.
        let spike_idx = (4 * 9 + 4) * 2;
        tile.heightmap[spike_idx..spike_idx + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        let spike_before = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            9,
            terrain.height_range,
            4,
            4,
        );

        SmoothTool.apply(
            &unit_brush(64.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            1.0,
        );

        let spike_after = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            9,
            terrain.height_range,
            4,
            4,
        );
        assert!(
            spike_after < spike_before,
            "smooth should reduce spike: before={spike_before}, after={spike_after}",
        );
    }

    #[test]
    fn flatten_tool_pulls_toward_hit_point_height() {
        let mut tile = flat_tile(17, u16::MAX);
        let terrain = terrain(17);
        let target = 3.0;
        FlattenTool.apply(
            &unit_brush(64.0),
            Vec3::new(32.0, target, 32.0),
            &mut tile,
            &terrain,
            1.0,
        );
        // After one full-strength flatten, vertices should be at target.
        let centre = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            17,
            terrain.height_range,
            8,
            8,
        );
        assert!(
            (centre - target).abs() < 0.5,
            "flatten should pull to target {target}, got {centre}",
        );
    }

    #[test]
    fn tool_names_and_icons_are_non_empty() {
        for tool in [
            RaiseTool.name(),
            LowerTool.name(),
            SmoothTool.name(),
            FlattenTool.name(),
        ] {
            assert!(!tool.is_empty());
        }
        for icon in [
            RaiseTool.icon(),
            LowerTool.icon(),
            SmoothTool.icon(),
            FlattenTool.icon(),
        ] {
            assert!(!icon.is_empty());
        }
    }

    #[test]
    fn r32_float_heightmap_round_trips_through_raise() {
        let resolution = 17u32;
        let mut bytes = Vec::with_capacity((resolution * resolution) as usize * 4);
        for _ in 0..(resolution * resolution) {
            bytes.extend_from_slice(&5.0f32.to_le_bytes());
        }
        let mut tile = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: bytes,
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
        };
        let mut terrain = terrain(resolution);
        terrain.heightmap_format = HeightmapFormat::R32Float;
        RaiseTool.apply(
            &unit_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.1,
        );
        let centre = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            resolution,
            terrain.height_range,
            8,
            8,
        );
        assert!(centre > 5.0);
        assert!(centre.is_finite());
    }
}
