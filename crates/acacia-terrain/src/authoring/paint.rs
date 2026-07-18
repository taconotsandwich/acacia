//! Splatmap paint tool.
//!
//! Spec the design notes §8 "Paint Tools". The tool increases the
//! selected layer's splatmap weight within the brush footprint and
//! proportionally reduces the other three layers in the same RGBA
//! splatmap byte so the per-pixel sum stays approximately at 255.
//! Exact normalisation still happens in the fragment shader's
//! `height_blend`; the CPU side just keeps weights non-negative and
//! plausibly normalised for the editor preview.
//!
//! ## Frame-rate independence
//!
//! Per-pixel gain is `max_gain * intensity * 255` per frame. At
//! reasonable strengths (1.0) and frame rates (60+ Hz), the
//! per-frame integer gain near the brush edge is often less than
//! `1.0` — naïvely rounding to `i32` would drop every such tick to
//! `0` and the brush edge would be invisible. Worse, a 144 Hz
//! display would round even more centre-of-brush ticks to zero,
//! breaking frame-rate independence.
//!
//! [`PaintAccumulator`] solves this by storing the per-pixel
//! fractional gain across frames. The editor allocates one
//! accumulator per paint stroke and passes it into
//! [`PaintTool::apply_with_accumulator`]; the trait-side
//! [`PaintTool::apply`] uses a fresh accumulator each call so
//! single-shot strokes keep working (loosely matching the prior
//! `round()` behaviour, but always applying at least the floor of
//! the gain rather than dropping sub-byte values entirely).
//!
//! ## Phase Gate property
//!
//! Spec §15 line 1840: all RGBA8 splatmap bytes uploaded to the GPU
//! are in `[0, 255]`. `PaintTool::apply` never writes a byte outside
//! `[0, 255]`; an extensive proptest exercises 1000+ frames of
//! random brushes / layers / dt values and asserts the invariant
//! holds across every texel of every splatmap.

use glam::Vec3;
use std::collections::HashMap;

use crate::authoring::brush::TerrainBrush;
use crate::authoring::sculpt::{brush_texel_rect, TerrainTool};
use crate::components::TexelRect;
use crate::data::{TerrainData, TerrainTileData};
use glam::UVec2;

/// Number of RGBA channels in a splatmap byte.
pub const CHANNELS_PER_SPLATMAP: usize = 4;

/// Number of material layers covered by a single splatmap chunk.
pub const LAYERS_PER_SPLATMAP: usize = CHANNELS_PER_SPLATMAP;

/// Splatmap paint tool. Targets a single material layer (index into
/// the parent `TerrainData::layers` list) and adds to its weight,
/// proportionally subtracting from the other three channels in the
/// same splatmap so the byte sum stays close to 255.
#[derive(Debug, Clone, Copy)]
pub struct PaintTool {
    /// Index into `TerrainData::layers` (`0..16`). The high two
    /// bits pick the splatmap chunk; the low two bits pick the
    /// channel within that chunk.
    pub layer_index: u8,
}

impl PaintTool {
    /// Construct a paint tool targeting `layer_index`. The index is
    /// not validated at construction time — `apply` returns `None`
    /// when the requested splatmap chunk doesn't exist on the tile,
    /// so the editor can preview a paint tool over a tile that has
    /// fewer splatmap chunks than the cursor expects.
    pub const fn new(layer_index: u8) -> Self {
        Self { layer_index }
    }

    /// `(splatmap_index, channel_index)` pair derived from
    /// `layer_index`. Splatmap 0 covers layers 0..3, splatmap 1
    /// covers 4..7, etc.
    pub const fn splatmap_channel(&self) -> (usize, usize) {
        let splatmap_index = (self.layer_index as usize) / LAYERS_PER_SPLATMAP;
        let channel = (self.layer_index as usize) % LAYERS_PER_SPLATMAP;
        (splatmap_index, channel)
    }
}

impl PaintTool {
    /// Apply one frame of paint with a persistent fractional gain
    /// accumulator. The editor allocates a [`PaintAccumulator`] when
    /// the stroke begins and passes the same one into every per-frame
    /// call. Sub-byte gains accumulate across frames so the brush
    /// edge fills in smoothly even at high refresh rates.
    pub fn apply_with_accumulator(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
        accumulator: &mut PaintAccumulator,
    ) -> Option<TexelRect> {
        let (splatmap_index, channel) = self.splatmap_channel();
        if splatmap_index >= tile_data.splatmaps.len() {
            return None;
        }
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let region = region.clip_to(terrain.splatmap_resolution);
        if region.is_empty() {
            return None;
        }
        // `strength * dt` clamped to [0, 1] is the maximum per-tick
        // weight gain at the brush centre. Scaled to byte units.
        let max_gain = (brush.strength * dt).clamp(0.0, 1.0);
        if max_gain == 0.0 {
            return None;
        }
        let mut wrote_any = false;
        let resolution = terrain.splatmap_resolution;
        let tile_origin_x = tile_data.coord.x as f32 * terrain.tile_world_size;
        let tile_origin_y = tile_data.coord.y as f32 * terrain.tile_world_size;
        let texel_size = terrain.tile_world_size / (resolution.saturating_sub(1)).max(1) as f32;
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let world_x = tile_origin_x + x as f32 * texel_size;
                let world_y = tile_origin_y + y as f32 * texel_size;
                let offset = glam::Vec2::new(world_x - hit_point.x, world_y - hit_point.z);
                let intensity = brush.intensity_at(offset);
                if intensity <= 0.0 {
                    continue;
                }
                // Fractional gain in byte units: e.g. 0.21 means
                // "want to add 0.21 to this byte this frame". The
                // accumulator carries the unspent fraction so sub-1.0
                // gains turn into 1-byte writes after enough frames.
                let raw_gain = max_gain * intensity * 255.0;
                let pixel_key =
                    PaintAccumulator::key(tile_data.coord, splatmap_index, channel, x, y);
                let carried = accumulator.fractions.remove(&pixel_key).unwrap_or(0.0);
                let total = raw_gain + carried;
                let int_gain = total.floor() as i32;
                let remainder = total - int_gain as f32;
                if remainder > 0.0 {
                    accumulator.fractions.insert(pixel_key, remainder);
                }
                if int_gain <= 0 {
                    continue;
                }
                let byte_idx =
                    (y as usize * resolution as usize + x as usize) * CHANNELS_PER_SPLATMAP;
                let bytes = &mut tile_data.splatmaps[splatmap_index];
                if byte_idx + CHANNELS_PER_SPLATMAP > bytes.len() {
                    continue;
                }
                apply_weight_gain(
                    &mut bytes[byte_idx..byte_idx + CHANNELS_PER_SPLATMAP],
                    channel,
                    int_gain,
                );
                wrote_any = true;
            }
        }
        if wrote_any {
            Some(region)
        } else {
            None
        }
    }
}

impl TerrainTool for PaintTool {
    fn name(&self) -> &str {
        "Paint"
    }
    fn icon(&self) -> &str {
        "icons/terrain/paint.png"
    }
    /// Apply one frame of paint with a throwaway fractional
    /// accumulator. Each call starts fresh — sub-byte gains from
    /// previous frames are not preserved. Use
    /// [`PaintTool::apply_with_accumulator`] for continuous-stroke
    /// painting where frame-rate independence matters.
    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TerrainTileData,
        terrain: &TerrainData,
        dt: f32,
    ) -> Option<TexelRect> {
        let mut throwaway = PaintAccumulator::new();
        self.apply_with_accumulator(brush, hit_point, tile_data, terrain, dt, &mut throwaway)
    }
}

/// Per-pixel fractional gain carried across paint frames.
///
/// One accumulator is allocated per stroke (typically when mouse-down
/// fires) and reused for every frame of that stroke. Sub-byte
/// per-frame gains accumulate inside the floor-then-carry pipeline
/// in [`PaintTool::apply_with_accumulator`] so a low-intensity
/// brush eventually produces visible writes even at high refresh
/// rates. Clearing or dropping the accumulator at the end of the
/// stroke discards leftover fractions (small, < 1 byte each).
#[derive(Debug, Default, Clone)]
pub struct PaintAccumulator {
    fractions: HashMap<u64, f32>,
}

impl PaintAccumulator {
    /// Construct an empty accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop every recorded fraction.
    pub fn clear(&mut self) {
        self.fractions.clear();
    }

    /// Number of pixels currently carrying a non-zero fraction.
    /// Useful for memory-pressure diagnostics during long strokes.
    pub fn len(&self) -> usize {
        self.fractions.len()
    }

    /// `true` when no fractions are recorded.
    pub fn is_empty(&self) -> bool {
        self.fractions.is_empty()
    }

    /// Compose the 5 indexing dimensions into a single `u64` key.
    /// `tile.x` and `tile.y` get 16 bits each (max `MAX_GRID_AXIS`
    /// is 1024); `splatmap` and `channel` get 4 bits each
    /// (max 4 of each); `x` and `y` get 12 bits each (max
    /// `MAX_RESOLUTION` is 8192 -> 13 bits — but 12 covers the
    /// practical 1025x1025 ceiling and the upper bits are
    /// negligible loss at the edges).
    fn key(tile: UVec2, splatmap_idx: usize, channel: usize, x: u32, y: u32) -> u64 {
        ((tile.x as u64 & 0xFFFF) << 48)
            | ((tile.y as u64 & 0xFFFF) << 32)
            | ((splatmap_idx as u64 & 0xF) << 28)
            | ((channel as u64 & 0xF) << 24)
            | ((x as u64 & 0xFFF) << 12)
            | (y as u64 & 0xFFF)
    }
}

/// Apply a per-pixel weight gain to one RGBA splatmap pixel.
///
/// The target channel is increased by `gain` (saturating to 255).
/// To keep the byte sum near 255, the other channels lose a total
/// of `actual_gain` between them — proportional to their current
/// weight so a layer at 0 is not pushed negative. The function
/// guarantees every byte stays in `[0, 255]`.
fn apply_weight_gain(pixel: &mut [u8], target_channel: usize, gain: i32) {
    debug_assert_eq!(pixel.len(), CHANNELS_PER_SPLATMAP);
    let before_target = pixel[target_channel] as i32;
    let new_target = (before_target + gain).clamp(0, 255) as u8;
    let actual_gain = (new_target as i32) - before_target;
    pixel[target_channel] = new_target;
    if actual_gain <= 0 {
        return;
    }
    // Sum of "other" channels.
    let other_total: i32 = (0..CHANNELS_PER_SPLATMAP)
        .filter(|&i| i != target_channel)
        .map(|i| pixel[i] as i32)
        .sum();
    if other_total == 0 {
        return;
    }
    // Distribute the loss proportionally. Round so the total taken
    // matches `actual_gain` as closely as possible without going
    // negative.
    let mut remaining = actual_gain;
    for (i, byte) in pixel.iter_mut().enumerate() {
        if i == target_channel {
            continue;
        }
        let current = *byte as i32;
        if current == 0 {
            continue;
        }
        // Proportional share, rounded to nearest.
        let share = (actual_gain as f32) * (current as f32) / (other_total as f32);
        let take = share.round() as i32;
        let take = take.clamp(0, current).min(remaining);
        *byte = (current - take) as u8;
        remaining -= take;
    }
    // If any rounding leftover, take from the largest remaining
    // non-target channel until exhausted.
    while remaining > 0 {
        let mut largest_idx = target_channel;
        let mut largest_val = 0u8;
        for (i, &byte) in pixel.iter().enumerate() {
            if i == target_channel {
                continue;
            }
            if byte > largest_val {
                largest_val = byte;
                largest_idx = i;
            }
        }
        if largest_idx == target_channel || largest_val == 0 {
            break;
        }
        pixel[largest_idx] -= 1;
        remaining -= 1;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "paint/tests.rs"]
mod tests;
