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
//! - [`StampTool`]: applies a 2D heightmap [`StampPattern`] inside
//!   the brush footprint, sampled bilinearly and composed via a
//!   [`StampMode`] (Add / SetMax / Multiply).
//! - [`NoiseTool`]: adds procedural value-noise to heights inside
//!   the brush, scaled by the brush falloff and a per-stroke seed
//!   for deterministic playback.

use glam::{UVec2, Vec2, Vec3};
use thiserror::Error;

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
// StampTool
// ---------------------------------------------------------------------------

/// Composition mode for [`StampTool`].
///
/// Spec §8 "Sculpt Tools" leaves the mode set open; this slice ships
/// the three most common: an additive blend (the default), a non-
/// destructive max-blend (useful for "carving up" terrain without
/// dipping below the existing surface) and a multiplicative blend
/// (useful for scaling existing terrain).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StampMode {
    /// `height += stamp * scale * intensity` — the default.
    #[default]
    Add,
    /// `height = max(height, current + stamp * scale * intensity)`.
    /// The stamp can only raise the surface, never lower it.
    SetMax,
    /// `height *= 1 + stamp * scale * intensity`. A flat stamp at
    /// value `1.0` doubles existing heights.
    Multiply,
}

/// Errors returned by [`StampPattern::new`].
#[derive(Debug, Clone, PartialEq, Error)]
pub enum StampError {
    /// Resolution was zero.
    #[error("stamp resolution must be greater than zero")]
    ZeroResolution,
    /// `heights.len()` did not match `resolution * resolution`.
    #[error("stamp height buffer length {got} does not match resolution {resolution}^2")]
    LengthMismatch {
        /// Number of samples received.
        got: usize,
        /// Expected resolution side length.
        resolution: u32,
    },
    /// A sample contained a NaN or infinite component.
    #[error("stamp sample at index {index} is not finite")]
    NonFiniteSample {
        /// Offending index.
        index: usize,
    },
}

/// A 2D heightmap stamp consumed by [`StampTool`].
///
/// Heights are stored row-major (`heights[y * resolution + x]`) in
/// world units (metres). Outside the `[0, 1]` UV range the pattern
/// is clamped to its edge texel.
#[derive(Debug, Clone, PartialEq)]
pub struct StampPattern {
    heights: Vec<f32>,
    resolution: u32,
}

impl StampPattern {
    /// Construct a stamp pattern from a row-major height buffer.
    pub fn new(heights: Vec<f32>, resolution: u32) -> Result<Self, StampError> {
        if resolution == 0 {
            return Err(StampError::ZeroResolution);
        }
        let expected = (resolution as usize).saturating_mul(resolution as usize);
        if heights.len() != expected {
            return Err(StampError::LengthMismatch {
                got: heights.len(),
                resolution,
            });
        }
        for (index, value) in heights.iter().enumerate() {
            if !value.is_finite() {
                return Err(StampError::NonFiniteSample { index });
            }
        }
        Ok(Self {
            heights,
            resolution,
        })
    }

    /// Stamp side length in texels.
    pub fn resolution(&self) -> u32 {
        self.resolution
    }

    /// Row-major view of the stored heights.
    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    /// Bilinear sample at normalised UV `(u, v)`. Out-of-range UVs
    /// are clamped to the edge texel.
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        if self.resolution == 0 {
            return 0.0;
        }
        let max_index = (self.resolution - 1) as f32;
        let u_clamped = u.clamp(0.0, 1.0);
        let v_clamped = v.clamp(0.0, 1.0);
        let fx = u_clamped * max_index;
        let fy = v_clamped * max_index;
        let x0 = fx.floor() as u32;
        let y0 = fy.floor() as u32;
        let x1 = (x0 + 1).min(self.resolution - 1);
        let y1 = (y0 + 1).min(self.resolution - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let res = self.resolution as usize;
        let h00 = self.heights[y0 as usize * res + x0 as usize];
        let h10 = self.heights[y0 as usize * res + x1 as usize];
        let h01 = self.heights[y1 as usize * res + x0 as usize];
        let h11 = self.heights[y1 as usize * res + x1 as usize];
        let top = h00 + (h10 - h00) * tx;
        let bot = h01 + (h11 - h01) * tx;
        top + (bot - top) * ty
    }
}

/// Applies a 2D heightmap [`StampPattern`] inside the brush footprint.
///
/// The stamp's UV space is mapped onto the brush's circumscribed
/// square: the brush centre samples `(0.5, 0.5)` and the corners
/// sample `(0, 0)`..`(1, 1)`. `scale` multiplies the sampled height
/// before composition; `mode` controls how it folds into the existing
/// height.
///
/// Unlike the time-based tools, the stamp is a one-shot operation
/// (it does not multiply by `dt`). The brush falloff still gates the
/// composition so the stamp fades out toward the brush edge, matching
/// the soft-stamp behaviour the spec illustrates in §8.
#[derive(Debug, Clone)]
pub struct StampTool {
    /// Pattern sampled per texel inside the brush footprint.
    pub pattern: StampPattern,
    /// Per-texel multiplier on the sampled stamp height.
    pub scale: f32,
    /// Composition mode.
    pub mode: StampMode,
}

impl StampTool {
    /// Construct a new [`StampTool`] with the additive default mode.
    pub fn new(pattern: StampPattern, scale: f32) -> Self {
        Self {
            pattern,
            scale,
            mode: StampMode::Add,
        }
    }

    /// Builder helper to override [`StampMode`].
    pub fn with_mode(mut self, mode: StampMode) -> Self {
        self.mode = mode;
        self
    }
}

impl TerrainTool for StampTool {
    fn name(&self) -> &str {
        "Stamp"
    }
    fn icon(&self) -> &str {
        "icons/terrain/stamp.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        _dt: f32,
    ) -> Option<TexelRect> {
        if !self.scale.is_finite()
            || brush.radius <= 0.0
            || !brush.radius.is_finite()
            || self.pattern.resolution == 0
        {
            return None;
        }
        let resolution = terrain.heightmap_resolution;
        let format = terrain.heightmap_format;
        let height_range = terrain.height_range;
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let tile_origin = Vec2::new(
            tile_data.coord.x as f32 * terrain.tile_world_size,
            tile_data.coord.y as f32 * terrain.tile_world_size,
        );
        let texel_size = terrain.tile_world_size
            / (terrain.heightmap_resolution.saturating_sub(1)).max(1) as f32;
        if texel_size <= 0.0 || !texel_size.is_finite() {
            return None;
        }
        let radius = brush.radius;
        let hit_xz = Vec2::new(hit_point.x, hit_point.z);
        let mode = self.mode;
        let scale = self.scale;
        for_each_texel_in_region(
            brush,
            hit_point,
            tile_data.coord,
            terrain,
            &region,
            |x, y, intensity| {
                let world = tile_origin + Vec2::new(x as f32 * texel_size, y as f32 * texel_size);
                let offset = world - hit_xz;
                // Map the brush's circumscribed square `[-radius, radius]^2`
                // onto the stamp UV `[0, 1]^2`. The brush centre falls at
                // (0.5, 0.5); brush corners reach (0, 0)..(1, 1).
                let u = 0.5 + offset.x / (2.0 * radius);
                let v = 0.5 + offset.y / (2.0 * radius);
                let sample = self.pattern.sample(u, v);
                let weighted = sample * scale * intensity;
                let current = sample_height_nearest(
                    &tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                );
                let next = match mode {
                    StampMode::Add => current + weighted,
                    StampMode::SetMax => current.max(current + weighted),
                    StampMode::Multiply => current * (1.0 + weighted),
                };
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
// NoiseTool
// ---------------------------------------------------------------------------

/// Adds procedural value-noise to heights inside the brush.
///
/// The noise is deterministic from `(seed, world_x, world_z)`, so
/// replaying a stroke (e.g. undo / redo, or a recorded playback)
/// reproduces the same per-texel delta. The per-texel height delta is:
///
/// `delta = amplitude * value_noise(world_x * frequency, world_z * frequency) * intensity`
///
/// where `intensity` is the brush falloff at the texel.
///
/// The noise function is an inline value-noise (2D integer-lattice
/// hash + smoothstep interpolation) so the authoring layer keeps zero
/// new crate dependencies. Value noise is cheaper than Perlin and
/// has slightly more obvious axis-aligned bands, but for editor-time
/// sculpting at metre-scale frequencies the difference is invisible.
#[derive(Debug, Clone, Copy)]
pub struct NoiseTool {
    /// Per-stroke seed. Two strokes with the same seed produce
    /// bitwise-identical noise.
    pub seed: u64,
    /// Spatial frequency in cycles per metre. Higher values produce
    /// finer detail.
    pub frequency: f32,
    /// Peak height delta in metres at full brush intensity and a
    /// noise sample of 1.0.
    pub amplitude: f32,
}

impl Default for NoiseTool {
    fn default() -> Self {
        Self {
            seed: 0,
            frequency: 0.25,
            amplitude: 1.0,
        }
    }
}

impl TerrainTool for NoiseTool {
    fn name(&self) -> &str {
        "Noise"
    }
    fn icon(&self) -> &str {
        "icons/terrain/noise.png"
    }
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        _dt: f32,
    ) -> Option<TexelRect> {
        if !self.frequency.is_finite()
            || !self.amplitude.is_finite()
            || self.amplitude == 0.0
            || self.frequency == 0.0
        {
            return None;
        }
        let resolution = terrain.heightmap_resolution;
        let format = terrain.heightmap_format;
        let height_range = terrain.height_range;
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let tile_origin = Vec2::new(
            tile_data.coord.x as f32 * terrain.tile_world_size,
            tile_data.coord.y as f32 * terrain.tile_world_size,
        );
        let texel_size = terrain.tile_world_size
            / (terrain.heightmap_resolution.saturating_sub(1)).max(1) as f32;
        if texel_size <= 0.0 || !texel_size.is_finite() {
            return None;
        }
        let seed = self.seed;
        let frequency = self.frequency;
        let amplitude = self.amplitude;
        for_each_texel_in_region(
            brush,
            hit_point,
            tile_data.coord,
            terrain,
            &region,
            |x, y, intensity| {
                let world = tile_origin + Vec2::new(x as f32 * texel_size, y as f32 * texel_size);
                let sample = value_noise_2d(world.x * frequency, world.y * frequency, seed);
                let delta = amplitude * sample * intensity;
                let current = sample_height_nearest(
                    &tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                );
                write_height(
                    &mut tile_data.heightmap,
                    format,
                    resolution,
                    height_range,
                    x,
                    y,
                    current + delta,
                );
            },
        );
        Some(region)
    }
}

/// 2D value-noise in `[-1, 1]`. Bilinear interpolation of an integer
/// lattice of hash-derived random values. Deterministic in
/// `(x, y, seed)`.
fn value_noise_2d(x: f32, y: f32, seed: u64) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let x0 = x.floor();
    let y0 = y.floor();
    let ix0 = x0 as i64;
    let iy0 = y0 as i64;
    let tx = x - x0;
    let ty = y - y0;
    // Smoothstep on the interpolant for visually smoother results
    // than raw bilinear.
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let h00 = lattice_value(ix0, iy0, seed);
    let h10 = lattice_value(ix0 + 1, iy0, seed);
    let h01 = lattice_value(ix0, iy0 + 1, seed);
    let h11 = lattice_value(ix0 + 1, iy0 + 1, seed);
    let top = h00 + (h10 - h00) * sx;
    let bot = h01 + (h11 - h01) * sx;
    top + (bot - top) * sy
}

/// Hash a signed `(x, y)` integer lattice cell plus a seed into a
/// pseudo-random value in `[-1, 1]`. Uses the same mixing primitive
/// (splitmix64) the standard library uses for `RandomState`.
fn lattice_value(x: i64, y: i64, seed: u64) -> f32 {
    let mut h = seed
        .wrapping_add(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((x as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add((y as u64).wrapping_mul(0x94D0_49BB_1331_11EB));
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    // Map [0, u32::MAX] -> [-1, 1].
    let bits = (h >> 32) as u32;
    (bits as f32 / u32::MAX as f32) * 2.0 - 1.0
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

/// Encode a sub-rectangle of caller-supplied world-space heights into a
/// heightmap blob, reusing the same per-texel [`write_height`] path the
/// sculpt brushes use (clamp to `height_range`, then R16Unorm range-map
/// or R32Float passthrough). `heights` is `region.width * region.height`
/// values in row-major order (row 0 first). Out-of-range texels are
/// skipped by `write_height`, so a `region` outside the grid is a no-op
/// rather than a panic — callers validate the region up front.
///
/// This is the shared encoder behind the terrain tile content FFI
/// (`acacia_terrain_create_tile` / `_update_tile` / `_write_heights`):
/// keeping it here guarantees script-authored and brush-authored
/// heightmaps are byte-identical for the same inputs and the same
/// format.
pub fn write_heights_region(
    heightmap: &mut [u8],
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    region: TexelRect,
    heights: &[f32],
) {
    let region_width = region.width as usize;
    for row in 0..region.height {
        for col in 0..region.width {
            let idx = (row as usize) * region_width + (col as usize);
            let Some(&height) = heights.get(idx) else {
                return;
            };
            write_height(
                heightmap,
                format,
                resolution,
                height_range,
                region.x + col,
                region.y + row,
                height,
            );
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
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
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
        let stamp = StampTool::new(
            StampPattern::new(vec![0.0; 4], 2).expect("2x2 zero stamp constructs"),
            1.0,
        );
        let noise = NoiseTool::default();
        for tool in [
            RaiseTool.name(),
            LowerTool.name(),
            SmoothTool.name(),
            FlattenTool.name(),
            stamp.name(),
            noise.name(),
        ] {
            assert!(!tool.is_empty());
        }
        for icon in [
            RaiseTool.icon(),
            LowerTool.icon(),
            SmoothTool.icon(),
            FlattenTool.icon(),
            stamp.icon(),
            noise.icon(),
        ] {
            assert!(!icon.is_empty());
        }
    }

    // -----------------------------------------------------------------
    // NoiseTool
    // -----------------------------------------------------------------

    fn r32_terrain(resolution: u32, height_range: (f32, f32)) -> TerrainData {
        let mut t = terrain(resolution);
        t.heightmap_format = HeightmapFormat::R32Float;
        t.height_range = height_range;
        t
    }

    fn flat_r32_tile(resolution: u32, value: f32) -> TerrainTileData {
        let count = (resolution * resolution) as usize;
        let mut heightmap = Vec::with_capacity(count * 4);
        for _ in 0..count {
            heightmap.extend_from_slice(&value.to_le_bytes());
        }
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        }
    }

    #[test]
    fn noise_tool_modifies_heights() {
        let resolution = 33u32;
        let terrain = r32_terrain(resolution, (-100.0, 100.0));
        let mut tile = flat_r32_tile(resolution, 0.0);
        let original = tile.heightmap.clone();
        let tool = NoiseTool {
            seed: 42,
            frequency: 0.5,
            amplitude: 5.0,
        };
        let rect = tool
            .apply(
                &unit_brush(20.0),
                Vec3::new(32.0, 0.0, 32.0),
                &mut tile,
                &terrain,
                1.0,
            )
            .expect("noise should affect the tile");
        assert!(!rect.is_empty());
        assert_ne!(
            tile.heightmap, original,
            "noise tool should mutate the heightmap"
        );
    }

    #[test]
    fn noise_tool_is_deterministic_with_seed() {
        let resolution = 33u32;
        let terrain = r32_terrain(resolution, (-100.0, 100.0));
        let mut tile_a = flat_r32_tile(resolution, 0.0);
        let mut tile_b = flat_r32_tile(resolution, 0.0);
        let tool = NoiseTool {
            seed: 12345,
            frequency: 0.4,
            amplitude: 3.0,
        };
        tool.apply(
            &unit_brush(16.0),
            Vec3::new(32.0, 0.0, 32.0),
            &mut tile_a,
            &terrain,
            1.0,
        );
        tool.apply(
            &unit_brush(16.0),
            Vec3::new(32.0, 0.0, 32.0),
            &mut tile_b,
            &terrain,
            1.0,
        );
        assert_eq!(
            tile_a.heightmap, tile_b.heightmap,
            "same seed must produce identical heightmaps"
        );

        // And a different seed must yield a different result, so the
        // determinism test isn't trivially passed by a no-op.
        let mut tile_c = flat_r32_tile(resolution, 0.0);
        let other = NoiseTool {
            seed: 99,
            frequency: 0.4,
            amplitude: 3.0,
        };
        other.apply(
            &unit_brush(16.0),
            Vec3::new(32.0, 0.0, 32.0),
            &mut tile_c,
            &terrain,
            1.0,
        );
        assert_ne!(
            tile_a.heightmap, tile_c.heightmap,
            "different seed should produce a different heightmap"
        );
    }

    #[test]
    fn noise_tool_respects_brush_falloff() {
        // With Smooth falloff, the centre texel of the brush should
        // see a larger noise delta than a texel near the brush edge
        // (averaged across many samples to dampen the random sign).
        let resolution = 65u32;
        let terrain = r32_terrain(resolution, (-100.0, 100.0));
        let mut tile = flat_r32_tile(resolution, 0.0);
        let centre_xz = Vec3::new(32.0, 0.0, 32.0);
        let brush = TerrainBrush {
            radius: 20.0,
            falloff: BrushFalloff::Smooth,
            strength: 1.0,
            shape: BrushShape::Circle,
        };
        let tool = NoiseTool {
            seed: 7,
            frequency: 0.3,
            amplitude: 10.0,
        };
        tool.apply(&brush, centre_xz, &mut tile, &terrain, 1.0);

        // Sample a band of texels at increasing distance from the
        // brush centre and confirm the average |delta| trends down.
        // (Single-sample variance can flip individual texels — we
        // average several to keep the test deterministic.)
        let texel_size = terrain.tile_world_size / (terrain.heightmap_resolution - 1) as f32;
        let centre_local = (centre_xz.x / texel_size) as u32;
        // Centre region: a 3x3 cluster around the cursor.
        let mut centre_sum = 0.0f32;
        let mut centre_count = 0u32;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let x = (centre_local as i32 + dx) as u32;
                let y = (centre_local as i32 + dy) as u32;
                let h = sample_height_nearest(
                    &tile.heightmap,
                    terrain.heightmap_format,
                    resolution,
                    terrain.height_range,
                    x,
                    y,
                );
                centre_sum += h.abs();
                centre_count += 1;
            }
        }
        let centre_avg = centre_sum / centre_count as f32;

        // Near-edge region: a 3x3 cluster at ~90% of the brush radius.
        // 0.9 * 20 m at 2 m texel size = ~9 texels from the centre.
        let edge_offset = (0.9 * brush.radius / texel_size) as u32;
        let mut edge_sum = 0.0f32;
        let mut edge_count = 0u32;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let x = (centre_local as i32 + edge_offset as i32 + dx) as u32;
                let y = (centre_local as i32 + dy) as u32;
                let h = sample_height_nearest(
                    &tile.heightmap,
                    terrain.heightmap_format,
                    resolution,
                    terrain.height_range,
                    x,
                    y,
                );
                edge_sum += h.abs();
                edge_count += 1;
            }
        }
        let edge_avg = edge_sum / edge_count as f32;

        assert!(
            centre_avg > edge_avg,
            "expected centre avg |delta| ({centre_avg}) > edge avg |delta| ({edge_avg})",
        );
    }

    // -----------------------------------------------------------------
    // StampTool
    // -----------------------------------------------------------------

    #[test]
    fn stamp_tool_applies_pattern() {
        // 4x4 stamp of all 5.0 applied at the tile centre should
        // raise the centre texel by ~5.0 (Constant falloff -> intensity 1).
        let resolution = 33u32;
        let terrain = r32_terrain(resolution, (-100.0, 100.0));
        let mut tile = flat_r32_tile(resolution, 0.0);
        let pattern =
            StampPattern::new(vec![5.0; 16], 4).expect("4x4 stamp of 5.0 should construct");
        let tool = StampTool::new(pattern, 1.0);
        let centre = Vec3::new(32.0, 0.0, 32.0);
        let rect = tool
            .apply(&unit_brush(8.0), centre, &mut tile, &terrain, 1.0)
            .expect("stamp should affect the tile");
        assert!(!rect.is_empty());

        let texel_size = terrain.tile_world_size / (terrain.heightmap_resolution - 1) as f32;
        let centre_x = (centre.x / texel_size) as u32;
        let centre_y = (centre.z / texel_size) as u32;
        let h = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            resolution,
            terrain.height_range,
            centre_x,
            centre_y,
        );
        assert!(
            (h - 5.0).abs() < 1e-3,
            "centre texel should equal stamp value, got {h}",
        );
    }

    #[test]
    fn stamp_tool_respects_brush_radius() {
        // A stamp pattern of all 5.0 should not affect texels outside
        // the brush radius, even though the stamp UV mapping would
        // otherwise reach them.
        let resolution = 65u32;
        let terrain = r32_terrain(resolution, (-100.0, 100.0));
        let mut tile = flat_r32_tile(resolution, 0.0);
        let pattern =
            StampPattern::new(vec![5.0; 16], 4).expect("4x4 stamp of 5.0 should construct");
        let tool = StampTool::new(pattern, 1.0);
        let centre = Vec3::new(32.0, 0.0, 32.0);
        let brush = unit_brush(8.0);
        tool.apply(&brush, centre, &mut tile, &terrain, 1.0);

        // Texel far outside the brush: 10x the brush radius from the
        // cursor. Should still be the flat starting value.
        let texel_size = terrain.tile_world_size / (terrain.heightmap_resolution - 1) as f32;
        let far_offset = ((brush.radius * 4.0) / texel_size) as u32;
        let centre_x = (centre.x / texel_size) as u32;
        let centre_y = (centre.z / texel_size) as u32;
        let far_x = (centre_x + far_offset).min(resolution - 1);
        let far_y = centre_y;
        let h = sample_height_nearest(
            &tile.heightmap,
            terrain.heightmap_format,
            resolution,
            terrain.height_range,
            far_x,
            far_y,
        );
        assert_eq!(h, 0.0, "texel outside brush radius should be untouched");
    }

    #[test]
    fn stamp_tool_bilinear_sampling() {
        // 2x2 stamp [[0, 1], [1, 0]] — a small "diagonal gradient".
        // sample(0, 0) = 0, sample(1, 0) = 1, sample(0, 1) = 1,
        // sample(1, 1) = 0, sample(0.5, 0.5) = 0.5.
        let pattern = StampPattern::new(vec![0.0, 1.0, 1.0, 0.0], 2)
            .expect("2x2 diagonal stamp should construct");
        assert!((pattern.sample(0.0, 0.0) - 0.0).abs() < 1e-5);
        assert!((pattern.sample(1.0, 0.0) - 1.0).abs() < 1e-5);
        assert!((pattern.sample(0.0, 1.0) - 1.0).abs() < 1e-5);
        assert!((pattern.sample(1.0, 1.0) - 0.0).abs() < 1e-5);
        assert!(
            (pattern.sample(0.5, 0.5) - 0.5).abs() < 1e-5,
            "centre should be 0.5"
        );
        // Out-of-range UVs clamp to edge values, not zero.
        assert!((pattern.sample(-1.0, 0.0) - 0.0).abs() < 1e-5);
        assert!((pattern.sample(2.0, 0.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn stamp_pattern_rejects_invalid_input() {
        assert_eq!(
            StampPattern::new(vec![1.0; 4], 0).unwrap_err(),
            StampError::ZeroResolution
        );
        assert!(matches!(
            StampPattern::new(vec![1.0; 5], 2).unwrap_err(),
            StampError::LengthMismatch {
                got: 5,
                resolution: 2
            }
        ));
        assert!(matches!(
            StampPattern::new(vec![f32::NAN, 0.0, 0.0, 0.0], 2).unwrap_err(),
            StampError::NonFiniteSample { index: 0 }
        ));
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
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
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
