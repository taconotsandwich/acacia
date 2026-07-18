use super::*;
use thiserror::Error;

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
