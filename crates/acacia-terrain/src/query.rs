//! CPU heightmap and splatmap sampling helpers.
//!
//! Spec the design notes section 12 ("C# API") lists `SampleHeight`,
//! `SampleNormal`, `SampleSplat`, and a `Raycast` as the runtime
//! queries the C# wrapper exposes. This module implements the
//! Rust-side primitives those wrappers will call into.
//!
//! Public API:
//!
//! - [`sample_height_bilinear`]: bilinear interpolation of a heightmap
//!   blob at any normalised UV in `[0, 1]`. Works for both
//!   [`HeightmapFormat::R16Unorm`] (mapped through `height_range`) and
//!   [`HeightmapFormat::R32Float`] (raw).
//! - [`sample_height_with_holes`]: same as [`sample_height_bilinear`]
//!   but returns [`HOLE_SENTINEL_HEIGHT`] when any of the four
//!   bilinear corners is flagged in the supplied [`HoleMask`]. Mirrors
//!   the Rapier collider sentinel so a hole reports the same height
//!   to physics queries and gameplay sampling.
//! - [`sample_terrain_height_world_xz`]: terrain-level entry point. A
//!   world-space `(x, z)` outside the `grid_size` footprint returns
//!   [`HOLE_SENTINEL_HEIGHT`]; inside the footprint, the caller
//!   supplies the per-tile heightmap (look-up is up to the runtime).
//! - [`sample_normal_central_difference`]: surface normal computed
//!   from a heightmap's central-difference gradient at a vertex.
//!
//! Phase Gate properties verified here:
//!
//! - "Heightmap interpolation is within bounds" — for any UV in `[0,
//!   1]` and any `height_range`, the returned value is clamped to
//!   `[min_height, max_height]`. Tested via proptest.
//! - "Tile out-of-bounds query returns `float.MinValue`" — covered by
//!   [`sample_terrain_height_world_xz`]'s OOB branch.
//! - "`SampleHeight` returns `float.MinValue` at a hole vertex" —
//!   covered by [`sample_height_with_holes`].

use glam::{UVec2, Vec3};

use crate::data::HeightmapFormat;
use crate::hole_mask::HoleMask;
use crate::physics::HOLE_SENTINEL_HEIGHT;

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

/// Hole-aware variant of [`sample_height_bilinear`]. Returns
/// [`HOLE_SENTINEL_HEIGHT`] (`f32::MIN`) when any of the four bilinear
/// corner vertices is flagged as a hole, matching the sentinel used
/// by the Rapier heightfield collider (see
/// [`crate::physics::HOLE_SENTINEL_HEIGHT`]). This makes physics and
/// gameplay sampling agree on what "no surface here" means.
///
/// When `hole_mask` is `None`, this delegates to
/// [`sample_height_bilinear`]. When the mask's resolution does not
/// match `resolution`, the function returns
/// [`HOLE_SENTINEL_HEIGHT`] rather than risk an
/// out-of-bounds index — the loader validates mask/heightmap
/// resolution agreement so this branch is only reached on a
/// programmer error.
///
/// Per spec §15 Phase Gate: `SampleHeight` at a hole vertex returns
/// `f32::MIN`.
pub fn sample_height_with_holes(
    heightmap: &[u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    uv: (f32, f32),
    hole_mask: Option<&HoleMask>,
) -> f32 {
    let Some(mask) = hole_mask else {
        return sample_height_bilinear(heightmap, format, resolution, height_range, uv);
    };
    if mask.resolution() != resolution {
        return HOLE_SENTINEL_HEIGHT;
    }
    if resolution == 0 {
        return HOLE_SENTINEL_HEIGHT;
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
    // Returning the sentinel when ANY of the four bilinear corners
    // is a hole is intentional: it makes the bilinear filter never
    // produce a finite height "near" a hole, so gameplay queries
    // (raycasts, character probes) cannot accidentally walk onto a
    // missing surface via interpolation. Mirrors the spec's
    // per-vertex hole semantics conservatively.
    let any_hole = probe(x0, y0) || probe(x1, y0) || probe(x0, y1) || probe(x1, y1);
    if any_hole {
        return HOLE_SENTINEL_HEIGHT;
    }

    sample_height_bilinear(heightmap, format, resolution, height_range, uv)
}

/// Terrain-level sampling entry point. Returns the bilinearly
/// interpolated height at a world-space `(x, z)` position, accounting
/// for hole vertices and queries that fall outside the terrain's
/// `grid_size` footprint.
///
/// `tile_lookup` is invoked at most once with the tile grid
/// coordinate the query lands on; it should return the tile's
/// heightmap bytes, hole mask, heightmap format, and resolution.
/// Returning `None` from the closure (tile not yet streamed in,
/// for example) produces [`HOLE_SENTINEL_HEIGHT`].
///
/// Per spec §15 Phase Gate "Tile out-of-bounds query": a world
/// position outside the grid returns `f32::MIN` instead of panicking
/// on an index-out-of-bounds access.
///
/// # Boundary semantics
///
/// The terrain footprint is the half-open rectangle
/// `[0, grid_size.x * tile_world_size) × [0, grid_size.y * tile_world_size)`.
/// A query exactly on the upper edge (e.g.
/// `x == grid_size.x as f32 * tile_world_size`) is treated as
/// out-of-bounds and returns [`HOLE_SENTINEL_HEIGHT`]. Callers that
/// want the last vertex of the last tile should query a position
/// strictly inside the rectangle.
///
/// # Invalid inputs
///
/// Returns [`HOLE_SENTINEL_HEIGHT`] without invoking `tile_lookup`
/// when any of these hold:
///
/// - `tile_world_size` is non-finite or `<= 0`.
/// - `grid_size.x == 0` or `grid_size.y == 0`.
/// - `world_xz` contains a non-finite component.
/// - `world_xz.0 < 0` or `world_xz.1 < 0`.
/// - `height_range` has a non-finite component or `min > max`.
pub fn sample_terrain_height_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> f32
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return HOLE_SENTINEL_HEIGHT;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return HOLE_SENTINEL_HEIGHT;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() {
        return HOLE_SENTINEL_HEIGHT;
    }
    if x < 0.0 || z < 0.0 {
        return HOLE_SENTINEL_HEIGHT;
    }
    if !height_range.0.is_finite() || !height_range.1.is_finite() || height_range.0 > height_range.1
    {
        return HOLE_SENTINEL_HEIGHT;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return HOLE_SENTINEL_HEIGHT;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let Some(tile) = tile_lookup(coord) else {
        return HOLE_SENTINEL_HEIGHT;
    };
    // Compute UV inside the tile from the world offset.
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    sample_height_with_holes(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        (u, v),
        tile.hole_mask,
    )
}

/// Borrowed view onto a tile's height-sampling inputs, returned by
/// the `tile_lookup` closure of [`sample_terrain_height_world_xz`].
///
/// `format` is carried in the struct (rather than as a separate
/// argument on [`sample_terrain_height_world_xz`]) so callers cannot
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
/// [`sample_terrain_height_world_xz`]: takes a `tile_lookup` closure
/// that returns the tile's heightmap + format + resolution, looks up
/// the texel nearest to the queried position, and calls
/// [`sample_normal_central_difference`] for the gradient.
///
/// Returns [`glam::Vec3::Y`] (the spec's "flat ground" fallback)
/// for any query that falls outside the terrain footprint, lands on
/// a tile that has not been streamed in, or otherwise hits an
/// invalid-input branch — matching the C# `Terrain.SampleNormal`
/// contract that surfaces a usable up vector even at the boundary.
pub fn sample_normal_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    world_xz: (f32, f32),
    tile_lookup: F,
) -> Vec3
where
    F: FnOnce(UVec2) -> Option<TileSampleData<'a>>,
{
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return Vec3::Y;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return Vec3::Y;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return Vec3::Y;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return Vec3::Y;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let Some(tile) = tile_lookup(coord) else {
        return Vec3::Y;
    };
    if tile.resolution == 0 {
        return Vec3::Y;
    }
    let local_x = x - (coord.x as f32) * tile_world_size;
    let local_z = z - (coord.y as f32) * tile_world_size;
    let u = (local_x / tile_world_size).clamp(0.0, 1.0);
    let v = (local_z / tile_world_size).clamp(0.0, 1.0);
    let max_index = (tile.resolution - 1) as f32;
    let tx = (u * max_index).round() as u32;
    let ty = (v * max_index).round() as u32;
    sample_normal_central_difference(
        tile.heightmap,
        tile.format,
        tile.resolution,
        height_range,
        tile_world_size,
        tx.min(tile.resolution - 1),
        ty.min(tile.resolution - 1),
    )
}

/// Terrain-level hole probe. Returns:
/// - `Some(true)` if the vertex nearest the world XZ position is
///   flagged as a hole in its tile's [`HoleMask`].
/// - `Some(false)` if the position lands on solid terrain.
/// - `None` if the query is outside the terrain footprint, the
///   tile is not loaded, or any invalid-input branch fires.
///
/// Unlike [`sample_height_with_holes`], this query does not collapse
/// "near a hole" into "is a hole" — it only checks the *nearest*
/// vertex. Use it for the C# `Terrain.IsHole` contract where a
/// gameplay script needs an unambiguous hole/solid/OOB tri-state
/// instead of `sample_height_world_xz`'s sentinel.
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
/// [`crate::TerrainTileData::splatmaps`]. Returns
/// `[0.0; MAX_LAYERS]` for any OOB / unloaded / invalid input.
pub fn sample_splat_world_xz<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    world_xz: (f32, f32),
    tile_splatmap_lookup: F,
) -> [f32; 16]
where
    F: FnOnce(UVec2) -> Option<TileSplatSample<'a>>,
{
    let zero = [0.0_f32; 16];
    if !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return zero;
    }
    if grid_size.x == 0 || grid_size.y == 0 {
        return zero;
    }
    let (x, z) = world_xz;
    if !x.is_finite() || !z.is_finite() || x < 0.0 || z < 0.0 {
        return zero;
    }
    let tile_x = (x / tile_world_size).floor() as i64;
    let tile_y = (z / tile_world_size).floor() as i64;
    if tile_x < 0 || tile_y < 0 || tile_x >= grid_size.x as i64 || tile_y >= grid_size.y as i64 {
        return zero;
    }
    let coord = UVec2::new(tile_x as u32, tile_y as u32);
    let Some(splat) = tile_splatmap_lookup(coord) else {
        return zero;
    };
    let resolution = splat.resolution;
    if resolution == 0 || splat.chunks.is_empty() {
        return zero;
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
            // Defensive: malformed splatmap; treat the chunk as
            // all zeros rather than indexing past its end.
            continue;
        }
        let base = chunk_idx * 4;
        for channel in 0..4 {
            out[base + channel] = (chunk[byte_offset + channel] as f32) / 255.0;
        }
    }
    out
}

/// Per-tile splatmap view passed back from the `tile_splatmap_lookup`
/// closure in [`sample_splat_world_xz`]. The chunks borrow directly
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
/// consider a DDA over tile coords + per-tile heightmap traversal,
/// landing in a future commit.
///
/// Spec §12 "C# API" / `Terrain.Raycast(origin, direction,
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
    let mut prev_above: Option<bool> = None;
    let mut prev_ray_y = ray_origin.y;
    let mut prev_terrain_y = sample_at(
        grid_size,
        tile_world_size,
        height_range,
        ray_origin,
        &tile_lookup,
    );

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
        if let Some(above_prev) = prev_above {
            if above_prev && !above_now {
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
fn sample_at<'a, F>(
    grid_size: UVec2,
    tile_world_size: f32,
    height_range: (f32, f32),
    pos: Vec3,
    tile_lookup: &F,
) -> f32
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    sample_terrain_height_world_xz(
        grid_size,
        tile_world_size,
        height_range,
        (pos.x, pos.z),
        tile_lookup,
    )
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

    // ------------------------------------------------------------------
    // Hole-aware sampling
    // ------------------------------------------------------------------

    #[test]
    fn sample_with_no_mask_matches_plain_bilinear() {
        let map = build_r16_heightmap(8, 12345);
        let plain = sample_height_bilinear(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (0.42, 0.13),
        );
        let with_mask = sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (0.42, 0.13),
            None,
        );
        assert!((plain - with_mask).abs() < 1e-4);
    }

    #[test]
    fn sample_returns_sentinel_when_a_corner_is_hole() {
        let map = build_r16_heightmap(8, 32768);
        let mut mask = HoleMask::new(8);
        // Punch a hole at (2, 2); UV (2/7, 2/7) lands exactly on it.
        mask.set_hole(2, 2, true).unwrap();
        let h = sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (2.0 / 7.0, 2.0 / 7.0),
            Some(&mask),
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn sample_returns_finite_when_all_corners_are_non_hole() {
        let map = build_r16_heightmap(8, 32768);
        let mut mask = HoleMask::new(8);
        // Punch a hole far away from the sampled cell.
        mask.set_hole(7, 7, true).unwrap();
        let h = sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (0.25, 0.25),
            Some(&mask),
        );
        assert!(h.is_finite());
        assert!(h > -50.0 && h < 500.0);
    }

    #[test]
    fn sample_returns_sentinel_when_2_of_4_corners_are_holes() {
        // Pins the "any-corner-is-hole -> sentinel" rule for the mixed
        // case the spec is silent on. The bilinear filter would
        // otherwise interpolate a finite height between two
        // non-hole corners, which would let gameplay queries walk
        // onto an invalid surface.
        let map = build_r16_heightmap(8, 32768);
        let mut mask = HoleMask::new(8);
        // UV (1.5/7, 1.5/7) falls inside the cell with corners
        // (1,1), (2,1), (1,2), (2,2). Punch two of them.
        mask.set_hole(1, 1, true).unwrap();
        mask.set_hole(2, 2, true).unwrap();
        let h = sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (1.5 / 7.0, 1.5 / 7.0),
            Some(&mask),
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn sample_returns_sentinel_when_mask_resolution_mismatches() {
        let map = build_r16_heightmap(8, 32768);
        // 4-vertex mask, but heightmap is 8-resolution.
        let mask = HoleMask::new(4);
        let h = sample_height_with_holes(
            &map,
            HeightmapFormat::R16Unorm,
            8,
            (-50.0, 500.0),
            (0.5, 0.5),
            Some(&mask),
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    // ------------------------------------------------------------------
    // Terrain-level world-XZ sampling (Phase Gate failure mode tests)
    // ------------------------------------------------------------------

    fn noop_lookup<'a>(_: UVec2) -> Option<TileSampleData<'a>> {
        None
    }

    #[test]
    fn world_xz_outside_grid_returns_sentinel() {
        // 2x2 grid of 256m tiles. World position (-100, -100) is below
        // the grid origin and must return the sentinel rather than
        // panicking on the negative-coord branch.
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (-100.0, -100.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_past_grid_max_returns_sentinel() {
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (10_000.0, 10_000.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_exactly_on_upper_edge_is_treated_as_oob() {
        // Spec: the terrain footprint is half-open [0, grid * size).
        // x = grid.x * tile_world_size lands exactly on the upper
        // edge and must return the sentinel rather than panicking on
        // an out-of-grid index.
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (512.0, 0.0), // 2 * 256 == upper edge in x
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (0.0, 512.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_just_inside_upper_edge_is_in_bounds() {
        // A query at (upper_edge - epsilon) must land in tile
        // (grid.x - 1, grid.y - 1) and consult `tile_lookup`.
        let map = build_r16_heightmap(8, u16::MAX);
        let mut visited = false;
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (511.999, 511.999),
            |coord| {
                visited = true;
                assert_eq!(coord, UVec2::new(1, 1));
                Some(TileSampleData {
                    heightmap: &map,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: None,
                    resolution: 8,
                })
            },
        );
        assert!(visited, "tile_lookup must run for in-bounds query");
        assert!((h - 500.0).abs() < 0.01);
    }

    #[test]
    fn world_xz_with_non_finite_inputs_returns_sentinel() {
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (f32::NAN, 0.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            f32::INFINITY,
            (-50.0, 500.0),
            (0.0, 0.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_with_invalid_height_range_returns_sentinel() {
        // Inverted range -> sentinel. Without the validation guard
        // the downstream clamp produces NaN, which would corrupt
        // gameplay queries silently.
        let map = build_r16_heightmap(8, u16::MAX);
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (500.0, -50.0), // min > max
            (128.0, 128.0),
            |_| {
                Some(TileSampleData {
                    heightmap: &map,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: None,
                    resolution: 8,
                })
            },
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
        // Non-finite range -> sentinel.
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (f32::NAN, 500.0),
            (128.0, 128.0),
            |_| {
                Some(TileSampleData {
                    heightmap: &map,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: None,
                    resolution: 8,
                })
            },
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_with_zero_grid_returns_sentinel() {
        let h = sample_terrain_height_world_xz(
            UVec2::new(0, 0),
            256.0,
            (-50.0, 500.0),
            (50.0, 50.0),
            noop_lookup,
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_inside_grid_returns_tile_sample() {
        let map = build_r16_heightmap(8, u16::MAX);
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            // Centre of tile (1, 1).
            (256.0 + 128.0, 256.0 + 128.0),
            |coord| {
                assert_eq!(coord, UVec2::new(1, 1));
                Some(TileSampleData {
                    heightmap: &map,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: None,
                    resolution: 8,
                })
            },
        );
        // u16::MAX everywhere -> max_height.
        assert!((h - 500.0).abs() < 0.01);
    }

    #[test]
    fn world_xz_tile_with_hole_at_sample_returns_sentinel() {
        let map = build_r16_heightmap(8, u16::MAX);
        let mut mask = HoleMask::new(8);
        // Punch every vertex.
        for y in 0..8 {
            for x in 0..8 {
                mask.set_hole(x, y, true).unwrap();
            }
        }
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (128.0, 128.0),
            |coord| {
                assert_eq!(coord, UVec2::new(0, 0));
                Some(TileSampleData {
                    heightmap: &map,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: Some(&mask),
                    resolution: 8,
                })
            },
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    #[test]
    fn world_xz_with_unloaded_tile_returns_sentinel() {
        let h = sample_terrain_height_world_xz(
            UVec2::new(2, 2),
            256.0,
            (-50.0, 500.0),
            (128.0, 128.0),
            noop_lookup, // Closure returns None -> tile not streamed.
        );
        assert_eq!(h, HOLE_SENTINEL_HEIGHT);
    }

    // ------------------------------------------------------------------
    // Spec §15 regression snapshot — central-difference normals on a
    // sinusoidal bump.
    // ------------------------------------------------------------------

    /// Spec §15 Phase Gate "Normal computation snapshot": for a 9x9
    /// heightmap with a sinusoidal bump, run the CPU normal
    /// computation (central difference formula from `query.rs`) and
    /// snapshot the resulting normal vectors. Drift in
    /// `sample_normal_central_difference` requires an explicit
    /// snapshot update.
    #[test]
    fn normal_central_difference_snapshot_on_sinusoidal_9x9() {
        const RES: u32 = 9;
        const TILE_SIZE: f32 = 8.0; // 8 metres edge -> 1 m per cell
        const MIN_H: f32 = 0.0;
        const MAX_H: f32 = 4.0;
        let mut map = Vec::with_capacity(((RES * RES) as usize) * 2);
        for y in 0..RES {
            for x in 0..RES {
                let fx = x as f32 / (RES - 1) as f32 * std::f32::consts::TAU;
                let fy = y as f32 / (RES - 1) as f32 * std::f32::consts::TAU;
                // Bump in the centre; height is normalised to [0, 1]
                // then mapped to a u16.
                let h = 0.5 + 0.5 * (fx.sin() * fy.sin());
                let raw = (h.clamp(0.0, 1.0) * u16::MAX as f32) as u16;
                map.extend_from_slice(&raw.to_le_bytes());
            }
        }
        let mut normals: Vec<(u32, u32, [f32; 3])> = Vec::new();
        for y in 0..RES {
            for x in 0..RES {
                let n = sample_normal_central_difference(
                    &map,
                    HeightmapFormat::R16Unorm,
                    RES,
                    (MIN_H, MAX_H),
                    TILE_SIZE,
                    x,
                    y,
                );
                // Round to 4 decimal places so FP noise doesn't churn
                // the snapshot between runs.
                let r = |v: f32| (v * 10_000.0).round() / 10_000.0;
                normals.push((x, y, [r(n.x), r(n.y), r(n.z)]));
            }
        }
        insta::assert_debug_snapshot!("normal_central_difference_sinusoidal_9x9", normals);
    }

    // -----------------------------------------------------------------
    // World-XZ normal / splat / hole probe tests
    // -----------------------------------------------------------------

    #[test]
    fn sample_normal_world_xz_flat_tile_returns_up() {
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0x8000);
        let mask = HoleMask::new(resolution);
        let n = sample_normal_world_xz(UVec2::new(1, 1), 10.0, (0.0, 10.0), (5.0, 5.0), |_coord| {
            Some(TileSampleData {
                heightmap: &heightmap,
                format: HeightmapFormat::R16Unorm,
                hole_mask: Some(&mask),
                resolution,
            })
        });
        // Flat surface -> normal points straight up.
        assert!((n - Vec3::Y).length() < 1e-3, "got {n:?}");
    }

    #[test]
    fn sample_normal_world_xz_out_of_bounds_falls_back_to_up() {
        let n = sample_normal_world_xz(UVec2::new(1, 1), 10.0, (0.0, 10.0), (999.0, 0.0), |_| None);
        assert_eq!(n, Vec3::Y);
    }

    #[test]
    fn is_hole_at_world_xz_solid_returns_false() {
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0);
        let mask = HoleMask::new(resolution);
        let result = is_hole_at_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| {
            Some(TileSampleData {
                heightmap: &heightmap,
                format: HeightmapFormat::R16Unorm,
                hole_mask: Some(&mask),
                resolution,
            })
        });
        assert_eq!(result, Some(false));
    }

    #[test]
    fn is_hole_at_world_xz_punched_returns_true() {
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0);
        let mut mask = HoleMask::new(resolution);
        // Punch the centre texel (2, 2).
        mask.set_hole(2, 2, true).unwrap();
        // World position that maps to texel (2, 2): u = 2/3 ~ 0.667,
        // local_x = 0.667 * 10 = 6.67. (round(0.667 * 3) = 2)
        let result = is_hole_at_world_xz(UVec2::new(1, 1), 10.0, (6.67, 6.67), |_| {
            Some(TileSampleData {
                heightmap: &heightmap,
                format: HeightmapFormat::R16Unorm,
                hole_mask: Some(&mask),
                resolution,
            })
        });
        assert_eq!(result, Some(true));
    }

    #[test]
    fn is_hole_at_world_xz_out_of_bounds_returns_none() {
        let result = is_hole_at_world_xz(UVec2::new(1, 1), 10.0, (999.0, 0.0), |_| None);
        assert_eq!(result, None);
    }

    #[test]
    fn is_hole_at_world_xz_missing_tile_returns_none() {
        let result = is_hole_at_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| None);
        assert_eq!(result, None);
    }

    #[test]
    fn sample_splat_world_xz_reads_rgba_channels() {
        // 4x4 splatmap, every texel = (40, 80, 120, 160) which
        // normalises to (~0.157, ~0.314, ~0.470, ~0.627).
        let resolution: u32 = 4;
        let chunks: Vec<Vec<u8>> = vec![{
            let mut bytes = Vec::with_capacity(4 * 4 * 4);
            for _ in 0..(resolution * resolution) {
                bytes.extend_from_slice(&[40, 80, 120, 160]);
            }
            bytes
        }];
        let weights = sample_splat_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| {
            Some(TileSplatSample {
                chunks: &chunks,
                resolution,
            })
        });
        assert!((weights[0] - 40.0 / 255.0).abs() < 1e-3);
        assert!((weights[1] - 80.0 / 255.0).abs() < 1e-3);
        assert!((weights[2] - 120.0 / 255.0).abs() < 1e-3);
        assert!((weights[3] - 160.0 / 255.0).abs() < 1e-3);
        // Channels 4..16 stay zero (no chunk 1+).
        for w in weights.iter().skip(4) {
            assert_eq!(*w, 0.0);
        }
    }

    #[test]
    fn sample_splat_world_xz_handles_multiple_chunks() {
        // 4x4 splatmap, two chunks. Chunk 0 -> all (50, 0, 0, 0);
        // chunk 1 -> all (0, 0, 0, 200). Expect channel 0 = 50/255,
        // channels 1..6 = 0, channel 7 = 200/255, rest = 0.
        let resolution: u32 = 4;
        let chunks: Vec<Vec<u8>> = vec![
            {
                let mut b = Vec::new();
                for _ in 0..16 {
                    b.extend_from_slice(&[50, 0, 0, 0]);
                }
                b
            },
            {
                let mut b = Vec::new();
                for _ in 0..16 {
                    b.extend_from_slice(&[0, 0, 0, 200]);
                }
                b
            },
        ];
        let weights = sample_splat_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| {
            Some(TileSplatSample {
                chunks: &chunks,
                resolution,
            })
        });
        assert!((weights[0] - 50.0 / 255.0).abs() < 1e-3);
        for w in weights.iter().skip(1).take(6) {
            assert_eq!(*w, 0.0);
        }
        assert!((weights[7] - 200.0 / 255.0).abs() < 1e-3);
        for w in weights.iter().skip(8) {
            assert_eq!(*w, 0.0);
        }
    }

    #[test]
    fn sample_splat_world_xz_out_of_bounds_returns_all_zeros() {
        let weights = sample_splat_world_xz(UVec2::new(1, 1), 10.0, (999.0, 0.0), |_| None);
        assert_eq!(weights, [0.0_f32; 16]);
    }

    // -----------------------------------------------------------------
    // Raycast tests
    // -----------------------------------------------------------------

    #[test]
    fn raycast_downward_into_flat_tile_hits_at_midheight() {
        // 4x4 tile, every texel 0x8000 -> world height ~5.0 with
        // range (0, 10). Ray from (5, 100, 5) pointing -Y should
        // hit at y ~ 5.0.
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0x8000);
        let mask = HoleMask::new(resolution);
        let hit = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 100.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
            200.0,
            0.5,
            |_| {
                Some(TileSampleData {
                    heightmap: &heightmap,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: Some(&mask),
                    resolution,
                })
            },
        )
        .expect("ray should hit a flat terrain");
        // Hit y should be ~5.0; allow half a step of slop.
        assert!(
            (hit.position.y - 5.0).abs() < 0.5,
            "expected hit y ~5, got {}",
            hit.position.y,
        );
        // Distance from y=100 to y=5 is ~95.
        assert!(
            (hit.distance - 95.0).abs() < 1.0,
            "expected distance ~95, got {}",
            hit.distance,
        );
        // Normal should point straight up for a flat tile.
        assert!((hit.normal - Vec3::Y).length() < 0.1);
    }

    #[test]
    fn raycast_upward_from_below_misses() {
        // Same flat tile as above. Ray from (5, -100, 5) pointing
        // straight up should miss (it never descends below terrain).
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0x8000);
        let mask = HoleMask::new(resolution);
        let hit = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, -100.0, 5.0),
            Vec3::new(0.0, 1.0, 0.0),
            200.0,
            0.5,
            |_| {
                Some(TileSampleData {
                    heightmap: &heightmap,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: Some(&mask),
                    resolution,
                })
            },
        );
        assert!(hit.is_none(), "ray starting below terrain shouldn't hit");
    }

    #[test]
    fn raycast_max_distance_short_circuits() {
        // Ray from y=1000 with max_distance 50 should miss
        // because the terrain is at y=5 (~995 metres below).
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0x8000);
        let mask = HoleMask::new(resolution);
        let hit = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 1000.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
            50.0,
            0.5,
            |_| {
                Some(TileSampleData {
                    heightmap: &heightmap,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: Some(&mask),
                    resolution,
                })
            },
        );
        assert!(hit.is_none());
    }

    #[test]
    fn raycast_invalid_inputs_return_none() {
        // Zero direction vector.
        let r = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 100.0, 5.0),
            Vec3::ZERO,
            100.0,
            0.5,
            |_| None,
        );
        assert!(r.is_none());
        // Zero step size.
        let r = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 100.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
            100.0,
            0.0,
            |_| None,
        );
        assert!(r.is_none());
        // Zero max distance.
        let r = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 100.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
            0.0,
            0.5,
            |_| None,
        );
        assert!(r.is_none());
    }

    #[test]
    fn raycast_through_hole_continues_past() {
        // Tile with the centre vertex marked as a hole. Ray
        // straight down at the hole should NOT report a hit on
        // the sentinel value; it should miss because the tile
        // is otherwise flat at y=5 (interpolated through the
        // hole returns the sentinel and we skip).
        // We can't perfectly check the "pass through" because
        // the stepped sampler hits the same sentinel value at
        // every step inside the hole region, so the result is
        // that no crossing is reported. That's exactly the
        // gameplay-correct behaviour.
        let resolution = 4;
        let heightmap = build_r16_heightmap(resolution, 0x8000);
        let mut mask = HoleMask::new(resolution);
        for y in 0..resolution {
            for x in 0..resolution {
                mask.set_hole(x, y, true).unwrap();
            }
        }
        let hit = raycast_terrain(
            UVec2::new(1, 1),
            10.0,
            (0.0, 10.0),
            Vec3::new(5.0, 100.0, 5.0),
            Vec3::new(0.0, -1.0, 0.0),
            200.0,
            0.5,
            |_| {
                Some(TileSampleData {
                    heightmap: &heightmap,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: Some(&mask),
                    resolution,
                })
            },
        );
        assert!(hit.is_none(), "all-hole tile shouldn't return a hit");
    }
}
