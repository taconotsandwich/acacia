//! CPU heightmap and splatmap sampling helpers.
//!
//! The C# wrapper exposes `SampleHeight`, `SampleNormal`,
//! `SampleSplat`, and a `Raycast` as runtime queries. This module
//! implements the Rust-side primitives those wrappers will call into.
//!
//! Public API:
//!
//! - [`sample_height_bilinear`]: bilinear interpolation of a heightmap
//!   blob at any normalised UV in `[0, 1]`. Works for both
//!   [`HeightmapFormat::R16Unorm`] (mapped through `height_range`) and
//!   [`HeightmapFormat::R32Float`] (raw).
//! - [`try_sample_height_with_holes`]: same as [`sample_height_bilinear`]
//!   but returns `None` when any of the four bilinear corners is flagged
//!   in the supplied [`HoleMask`].
//! - [`try_sample_terrain_height_world_xz`]: terrain-level entry point.
//!   Queries outside the footprint, over holes, against unloaded tiles,
//!   or against invalid metadata return `None`.
//! - [`sample_normal_central_difference`]: surface normal computed
//!   from a heightmap's central-difference gradient at a vertex.
//!
//! Properties verified here:
//!
//! - "Heightmap interpolation is within bounds" — for any UV in `[0,
//!   1]` and any `height_range`, the returned value is clamped to
//!   `[min_height, max_height]`. Tested via proptest.
//! - "Tile out-of-bounds query has no height" — covered by
//!   [`try_sample_terrain_height_world_xz`]'s OOB branch.
//! - "`SampleHeight` has no height at a hole vertex" — covered by
//!   [`try_sample_height_with_holes`].

use glam::{UVec2, Vec3};

use crate::hole_mask::{HOLE_SENTINEL_HEIGHT, HoleMask};
use acacia_core::HeightmapFormat;

mod height;
mod surface;

pub use height::{sample_height_bilinear, sample_height_nearest, try_sample_height_with_holes};
pub use surface::TerrainSurface;

/// Internal bridge for systems that must feed Rapier/editor drawing with
/// the same sentinel-backed height convention used by terrain colliders.
/// Release-facing query APIs use [`try_sample_terrain_height_world_xz`].
pub(crate) fn sample_terrain_height_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> f32
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    try_sample_terrain_height_world_xz(grid_size, tile_world_size, height_range, world_xz, tile_lookup)
        .unwrap_or(HOLE_SENTINEL_HEIGHT)
}

/// Terrain-level height sampling entry point. Returns `None` for
/// out-of-bounds positions, unloaded tiles, hole vertices, and invalid
/// terrain metadata.
pub fn try_sample_terrain_height_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Option<f32>
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    if !height_range.0.is_finite() || !height_range.1.is_finite() || height_range.0 > height_range.1 {
        return None;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() {
        return None;
    }
    if x < 0.0 || z < 0.0 {
        return None;
    }
    if !height_range.0.is_finite() || !height_range.1.is_finite() || height_range.0 > height_range.1 {
        return None;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return None;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let tile = tile_lookup(coord)?;
    // Compute UV inside the tile from the world offset.
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    try_sample_height_with_holes(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        (u, v),
        tile.hole_mask,
    )
}

/// Borrowed view onto a tile's height-sampling inputs, returned by
/// the `tile_lookup` closure of [`try_sample_terrain_height_world_xz`].
///
/// `format` is carried in the struct (rather than as a separate
/// argument on [`try_sample_terrain_height_world_xz`]) so callers cannot
/// accidentally hand the sampler a format that disagrees with the
/// tile bytes — the loader reports both together and they must stay
/// in sync.
#[derive(Debug, Clone, Copy)]
pub struct TileSampleData<'a> {
    /// Tile heightmap payload encoded in [`Self::format`].
    pub heightmap: &'a [u8],
    /// Pixel format of [`Self::heightmap`] — must match the parent
    /// [`crate::data::TerrainData::heightmap_format`].
    pub format: HeightmapFormat,
    /// Hole-mask for the tile. `None` is equivalent to an all-zero
    /// mask (no holes).
    pub hole_mask: Option<&'a HoleMask>,
    /// Vertices per edge in the tile (e.g. 513 or 1025).
    pub resolution: u32,
}

/// Terrain-level normal sampling. Returns the surface normal at a
/// world-space `(x, z)` position. Mirrors
/// [`try_sample_terrain_height_world_xz`]: takes a `tile_lookup` closure
/// that returns the tile's heightmap + format + resolution, looks up
/// the texel nearest to the queried position, and calls
/// [`sample_normal_central_difference`] for the gradient.
pub fn try_sample_normal_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Option<Vec3>
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return None;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return None;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let tile = tile_lookup(coord)?;
    if tile.resolution == 0 {
        return None;
    }
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    try_sample_height_with_holes(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        (u, v),
        tile.hole_mask,
    )?;
    let max_index = (tile.resolution - 1) as f32;
    let tx = (u * max_index).round() as u32;
    let ty = (v * max_index).round() as u32;
    Some(sample_normal_central_difference(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        tile_world_size,
        tx.min(tile.resolution - 1),
        ty.min(tile.resolution - 1),
    ))
}

pub(crate) fn try_sample_normal_world_xz_multitile<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Option<Vec3>
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return None;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return None;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let tile = tile_lookup(coord)?;
    if tile.resolution <= 1 {
        return (tile.resolution == 1).then_some(Vec3::Y);
    }
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    try_sample_height_with_holes(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        (u, v),
        tile.hole_mask,
    )?;
    let res = tile.resolution;
    let last = res - 1;
    let tx = (u * last as f32).round().min(last as f32) as u32;
    let ty = (v * last as f32).round().min(last as f32) as u32;
    let spacing = tile_world_size / last as f32;
    let sample_tile = |t: TileSampleData<'a>, sx: u32, sy: u32| -> f32 {
        sample_height_nearest(t.heightmap, t.format, t.resolution, height_range, sx, sy)
    };
    let matching_neighbor = |neighbor: UVec2| -> Option<TileSampleData<'a>> {
        tile_lookup(neighbor).filter(|n| n.resolution == res && n.format == tile.format)
    };

    let dh_dx = if tx == 0
        && coord.x > 0
        && let Some(left) = matching_neighbor(UVec2::new(coord.x - 1, coord.y))
    {
        (sample_tile(tile, 1, ty) - sample_tile(left, last - 1, ty)) / (2.0 * spacing)
    } else if tx == last
        && coord.x + 1 < grid_size.x
        && let Some(right) = matching_neighbor(UVec2::new(coord.x + 1, coord.y))
    {
        (sample_tile(right, 1, ty) - sample_tile(tile, last - 1, ty)) / (2.0 * spacing)
    } else if tx == 0 {
        (sample_tile(tile, 1, ty) - sample_tile(tile, 0, ty)) / spacing
    } else if tx == last {
        (sample_tile(tile, last, ty) - sample_tile(tile, last - 1, ty)) / spacing
    } else {
        (sample_tile(tile, tx + 1, ty) - sample_tile(tile, tx - 1, ty)) / (2.0 * spacing)
    };

    let dh_dz = if ty == 0
        && coord.y > 0
        && let Some(down) = matching_neighbor(UVec2::new(coord.x, coord.y - 1))
    {
        (sample_tile(tile, tx, 1) - sample_tile(down, tx, last - 1)) / (2.0 * spacing)
    } else if ty == last
        && coord.y + 1 < grid_size.y
        && let Some(up) = matching_neighbor(UVec2::new(coord.x, coord.y + 1))
    {
        (sample_tile(up, tx, 1) - sample_tile(tile, tx, last - 1)) / (2.0 * spacing)
    } else if ty == 0 {
        (sample_tile(tile, tx, 1) - sample_tile(tile, tx, 0)) / spacing
    } else if ty == last {
        (sample_tile(tile, tx, last) - sample_tile(tile, tx, last - 1)) / spacing
    } else {
        (sample_tile(tile, tx, ty + 1) - sample_tile(tile, tx, ty - 1)) / (2.0 * spacing)
    };

    Some(Vec3::new(-dh_dx, 1.0, -dh_dz).normalize_or_zero())
}

pub(crate) fn sample_normal_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Vec3
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    try_sample_normal_world_xz_multitile(grid_size, tile_world_size, height_range, world_xz, tile_lookup)
        .unwrap_or(Vec3::Y)
}

/// Terrain-level hole probe. Returns:
/// - `Some(true)` if the vertex nearest the world XZ position is
///   flagged as a hole in its tile's [`HoleMask`].
/// - `Some(false)` if the position lands on solid terrain.
/// - `None` if the query is outside the terrain footprint, the
///   tile is not loaded, or any invalid-input branch fires.
///
/// Unlike [`try_sample_height_with_holes`], this query does not collapse
/// "near a hole" into "is a hole" — it only checks the *nearest*
/// vertex. Use it for the C# `Terrain3D.IsHole` contract where a
/// gameplay script needs an unambiguous hole/solid/OOB tri-state
/// instead of height sampling's no-height result.
pub fn is_hole_at_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Option<bool>
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return None;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return None;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let tile = tile_lookup(coord)?;
    let mask = tile.hole_mask?;
    if mask.resolution() != tile.resolution || tile.resolution == 0 {
        return None;
    }
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    let max_index = (tile.resolution - 1) as f32;
    let tx = (u * max_index).round() as u32;
    let ty = (v * max_index).round() as u32;
    mask.is_hole(tx.min(tile.resolution - 1), ty.min(tile.resolution - 1))
        .ok()
}

/// Terrain-level splatmap probe. Returns the per-layer weights at a
/// world XZ position, in the same `[0, 1]` range the splatmap is
/// authored in. The output is `[f32; MAX_LAYERS]` (16 entries)
/// padded with zeros for layers past the tile's actual splatmap
/// chunk count.
///
/// `tile_splatmap_lookup` returns a slice of splatmap chunk bytes
/// (one chunk = 4 layer weights packed RGBA) plus the splatmap
/// resolution; callers (typically the FFI) collect this from
/// [`crate::TerrainTileData::splatmaps`].
pub fn try_sample_splat_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    world_xz: (f32, f32),
    tile_splatmap_lookup: F,
) -> Option<[f32; 16]>
where
    F: FnOnce(UVec2) -> Option<TileSplatSample<'a>>,
{
    let zero = [0.0_f32; 16];
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return None;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return None;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let splat = tile_splatmap_lookup(coord)?;
    let resolution = splat.resolution;
    if resolution == 0 {
        return None;
    }
    if splat.chunks.is_empty() {
        return Some(zero);
    }
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    let max_index = (resolution - 1) as f32;
    let tx = (u * max_index).round() as u32;
    let ty = (v * max_index).round() as u32;
    let texel_index = (ty as usize) * (resolution as usize) + (tx as usize);
    let byte_offset = texel_index * 4;
    let mut out = zero;
    for (chunk_idx, chunk) in splat.chunks.iter().enumerate().take(4) {
        if byte_offset + 4 > chunk.len() {
            return None;
        }
        let base = chunk_idx * 4;
        for channel in 0..4 {
            out[base + channel] = (chunk[byte_offset + channel] as f32) / 255.0;
        }
    }
    Some(out)
}

/// Per-tile splatmap view passed back from the `tile_splatmap_lookup`
/// closure in [`try_sample_splat_world_xz`]. The chunks borrow directly
/// from [`crate::data::TerrainTileData::splatmaps`] (a
/// `Vec<Vec<u8>>`), so callers can pass `&tile.splatmaps[..]`
/// without copying.
#[derive(Debug, Clone, Copy)]
pub struct TileSplatSample<'a> {
    /// Splatmap chunks. Each `Vec<u8>` is one RGBA8 chunk packing
    /// four layer weights per texel in row-major order. Up to 4
    /// chunks per tile = 16 layers total.
    pub chunks: &'a [Vec<u8>],
    /// Splatmap resolution (matches the parent
    /// [`crate::data::TerrainData::splatmap_resolution`]).
    pub resolution: u32,
}

/// Result of a terrain raycast — see [`raycast_terrain`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainRaycastHit {
    /// World-space position the ray pierced the terrain.
    pub position: Vec3,
    /// Terrain surface normal at the hit point.
    pub normal: Vec3,
    /// Distance from the ray origin to the hit point.
    pub distance: f32,
}

/// CPU-side terrain raycast. Walks the ray in steps of `step_size`
/// metres (default suggestion: `tile_world_size / heightmap_resolution`,
/// the per-vertex spacing) and returns the first step at which the
/// ray's Y coordinate dips below the bilinear-sampled terrain
/// height under it. Linearly interpolates the previous + current
/// step to refine the hit point to sub-step precision.
///
/// Returns `None` when:
/// - The ray points straight up (`direction.y >= 0` and the ray
///   origin is already above the terrain).
/// - The ray exits the terrain footprint before hitting anything.
/// - The walk reaches `max_distance` without intersecting.
/// - The terrain footprint is degenerate (`grid_size.x == 0`, etc.).
///
/// `direction` does not need to be normalised; the function
/// normalises internally so `max_distance` is in world metres.
///
/// **Performance**: this is a simple stepped intersection, O(N) in
/// `max_distance / step_size`. For real-time character physics
/// (200 metres at 0.5 m steps = 400 samples) this lands inside a
/// frame budget; for batch queries (AI line-of-sight at 10 km)
/// use a DDA over tile coordinates with per-tile heightmap traversal instead.
///
/// C# API: `Terrain3D.Raycast(origin, direction,
/// maxDistance, out hitPoint, out hitNormal)`.
#[allow(clippy::too_many_arguments)]
pub fn raycast_terrain<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    ray_origin: Vec3,
    ray_direction: Vec3,
    max_distance: f32,
    step_size: f32,
    tile_lookup: F,
) -> Option<TerrainRaycastHit>
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return None;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return None;
    }
    if !max_distance.is_finite() || max_distance <= 0.0 {
        return None;
    }
    if !step_size.is_finite() || step_size <= 0.0 {
        return None;
    }
    if !ray_origin.is_finite() || !ray_direction.is_finite() {
        return None;
    }
    let dir = ray_direction.normalize_or_zero();
    if dir.length_squared() < 1e-8 {
        return None;
    }

    // Sample at every step in `[0, max_distance]`. Track the
    // previous (distance, ray_y, terrain_y) so we can bracket the
    // first crossing.
    let mut prev_t = 0.0_f32;
    let mut prev_ray_y = ray_origin.y;
    let mut prev_terrain_y = sample_at(grid_size, tile_world_size, height_range, ray_origin, &tile_lookup);
    let mut prev_above: Option<bool> = (prev_terrain_y != HOLE_SENTINEL_HEIGHT).then_some(prev_ray_y > prev_terrain_y);

    let mut t = step_size;
    while t <= max_distance {
        let pos = ray_origin + dir * t;
        let terrain_y = sample_at(grid_size, tile_world_size, height_range, pos, &tile_lookup);
        // Skip samples that land on a hole / OOB — the ray
        // continues stepping rather than reporting a hit on the
        // sentinel value.
        if terrain_y == HOLE_SENTINEL_HEIGHT {
            prev_t = t;
            prev_ray_y = pos.y;
            prev_terrain_y = terrain_y;
            prev_above = None;
            t += step_size;
            continue;
        }
        let ray_y = pos.y;
        let above_now = ray_y > terrain_y;
        if let Some(above_prev) = prev_above
            && above_prev
            && !above_now
        {
            // Crossing: interpolate between prev and current
            // step. The fraction is where ray_y - terrain_y
            // crosses zero across the segment.
            let prev_gap = prev_ray_y - prev_terrain_y;
            let curr_gap = ray_y - terrain_y;
            let denom = prev_gap - curr_gap;
            let alpha = if denom.abs() > 1e-6 {
                (prev_gap / denom).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let hit_t = prev_t + alpha * (t - prev_t);
            let hit_pos = ray_origin + dir * hit_t;
            let normal = sample_normal_world_xz(
                grid_size,
                tile_world_size,
                height_range,
                (hit_pos.x, hit_pos.z),
                &tile_lookup,
            );
            // Interpolate the terrain Y between the previous
            // and current samples using the same alpha as the
            // ray parameter. Using `terrain_y` directly here
            // (the current step's sample) would land the hit
            // up to one step past the true intersection — for
            // a 0.5m step that's ~0.5m of vertical error which
            // characters notice as "feet floating".
            let hit_terrain_y = prev_terrain_y + alpha * (terrain_y - prev_terrain_y);
            return Some(TerrainRaycastHit {
                position: Vec3::new(hit_pos.x, hit_terrain_y, hit_pos.z),
                normal,
                distance: hit_t,
            });
        }
        prev_t = t;
        prev_above = Some(above_now);
        prev_ray_y = ray_y;
        prev_terrain_y = terrain_y;
        t += step_size;
    }
    None
}

/// Single-shot bilinear height sample at a world-space `Vec3` point
/// (ignoring Y). Helper for the raycast walker.
fn sample_at<'a, F>(grid_size: UVec2, tile_world_size: f32, height_range: (f32, f32), pos: Vec3, tile_lookup: &F) -> f32
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    sample_terrain_height_world_xz(grid_size, tile_world_size, height_range, (pos.x, pos.z), tile_lookup)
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
    let sample = |x: u32, y: u32| -> f32 { sample_height_nearest(heightmap, format, resolution, height_range, x, y) };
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
#[path = "tests/query/mod.rs"]
mod tests;
