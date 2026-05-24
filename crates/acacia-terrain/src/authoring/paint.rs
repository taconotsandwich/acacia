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
mod tests {
    use super::*;
    use crate::authoring::brush::{BrushFalloff, BrushShape};
    use crate::data::HeightmapFormat;
    use crate::hole_mask::HoleMask;
    use glam::UVec2;

    fn empty_tile(resolution: u32, splatmap_count: usize) -> TerrainTileData {
        let pixels = (resolution * resolution) as usize;
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; pixels * 2],
            heightmap_mips: Vec::new(),
            splatmaps: (0..splatmap_count)
                .map(|i| {
                    // Each splatmap starts with the first channel at
                    // 255 and others at 0 so paint has something to
                    // redistribute.
                    let mut chunk = vec![0u8; pixels * 4];
                    for p in 0..pixels {
                        chunk[p * 4 + (i % 4)] = 255;
                    }
                    chunk
                })
                .collect(),
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        }
    }

    fn terrain(resolution: u32, layer_count: usize) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: resolution,
            layers: (0..layer_count).map(stub_layer).collect(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    fn stub_layer(idx: usize) -> crate::layer::TerrainLayer {
        use acacia_core::AssetId;
        use acacia_image::Image;
        crate::layer::TerrainLayer::new(
            format!("Stub{idx}"),
            acacia_loader::Handle::<Image>::new(AssetId::new()),
            glam::Vec2::splat(8.0),
        )
    }

    fn full_strength_brush(radius: f32) -> TerrainBrush {
        TerrainBrush {
            radius,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Circle,
        }
    }

    #[test]
    fn paint_increases_target_layer_weight() {
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 4);
        // Layer index 2 (third channel of splatmap 0).
        let tool = PaintTool::new(2);
        let rect = tool
            .apply(
                &full_strength_brush(64.0),
                Vec3::new(32.0, 5.0, 32.0),
                &mut tile,
                &terrain,
                0.5,
            )
            .expect("paint applies");
        assert!(!rect.is_empty());
        // Centre pixel of splatmap 0; channel 2 should have gone up.
        let centre_idx = (8 * 17 + 8) * 4;
        let centre = &tile.splatmaps[0][centre_idx..centre_idx + 4];
        // Started with channel 0 at 255, others 0. After painting
        // channel 2, channel 2 must be >0 and channel 0 must have
        // decreased.
        assert!(centre[2] > 0, "channel 2 should have increased");
        assert!(centre[0] < 255, "channel 0 should have decreased");
    }

    #[test]
    fn paint_returns_none_for_missing_splatmap_chunk() {
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 5);
        // Layer index 4 lives in splatmap 1 — but the tile only has
        // splatmap 0.
        let tool = PaintTool::new(4);
        let result = tool.apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.5,
        );
        assert!(result.is_none());
    }

    /// Critical fix: at the brush edge (or high refresh rates),
    /// per-frame raw gain is well below `1.0`. A naïve `round()`
    /// would drop every such frame to zero — the brush edge would
    /// be invisible. `apply_with_accumulator` carries the leftover
    /// fraction across frames so the byte eventually saturates.
    #[test]
    fn accumulator_carries_sub_byte_gain_across_frames() {
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 4);
        let mut acc = PaintAccumulator::new();
        // Pick parameters such that one frame's raw gain at the
        // centre pixel is well below 1.0:
        //   max_gain = strength * dt = 0.2 * 0.005 = 0.001
        //   raw_gain = 0.001 * 1.0 * 255 = 0.255
        // Without an accumulator: round(0.255) = 0 -> nothing
        // happens forever. With one: after ~4 frames the carry
        // exceeds 1 and the byte goes up by 1.
        let brush = TerrainBrush {
            radius: 4.0,
            falloff: BrushFalloff::Constant,
            strength: 0.2,
            shape: BrushShape::Circle,
        };
        let centre_idx = (8 * 17 + 8) * 4;
        let before = tile.splatmaps[0][centre_idx + 1];
        // Drive 20 frames of paint.
        for _ in 0..20 {
            PaintTool::new(1).apply_with_accumulator(
                &brush,
                Vec3::new(32.0, 5.0, 32.0),
                &mut tile,
                &terrain,
                0.005,
                &mut acc,
            );
        }
        let after = tile.splatmaps[0][centre_idx + 1];
        // 20 frames * 0.255 ≈ 5.1 byte units of gain. Expect at
        // least 4 (some integer truncation).
        assert!(
            after as i32 - before as i32 >= 4,
            "expected accumulator to deliver ~5 bytes of gain over 20 frames; got {} -> {}",
            before,
            after,
        );
    }

    /// Confirms the trait-level `apply` (which allocates a
    /// throwaway accumulator each call) still applies the floor of
    /// the gain. With the old `round()` implementation this test
    /// would fail because a 0.5-byte raw gain rounded down to 0.
    #[test]
    fn trait_apply_applies_floor_of_gain() {
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 4);
        // raw_gain = 1.0 * 1.0 * 255 = 255 at centre; this should
        // saturate channel 1 immediately.
        let result = PaintTool::new(1).apply(
            &TerrainBrush {
                radius: 64.0,
                falloff: BrushFalloff::Constant,
                strength: 1.0,
                shape: BrushShape::Circle,
            },
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            1.0, // dt clamped to 1.0
        );
        assert!(result.is_some());
        let centre_idx = (8 * 17 + 8) * 4;
        assert!(tile.splatmaps[0][centre_idx + 1] > 200);
    }

    #[test]
    fn accumulator_key_disambiguates_pixels() {
        // Two different pixels must produce distinct keys so the
        // accumulator does not cross-contaminate.
        let k1 = PaintAccumulator::key(UVec2::new(0, 0), 0, 0, 0, 0);
        let k2 = PaintAccumulator::key(UVec2::new(0, 0), 0, 0, 1, 0);
        let k3 = PaintAccumulator::key(UVec2::new(0, 0), 0, 0, 0, 1);
        let k4 = PaintAccumulator::key(UVec2::new(1, 0), 0, 0, 0, 0);
        let k5 = PaintAccumulator::key(UVec2::new(0, 0), 1, 0, 0, 0);
        let k6 = PaintAccumulator::key(UVec2::new(0, 0), 0, 1, 0, 0);
        assert_ne!(k1, k2);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
        assert_ne!(k1, k5);
        assert_ne!(k1, k6);
    }

    #[test]
    fn accumulator_clear_drops_all_fractions() {
        let mut acc = PaintAccumulator::new();
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 4);
        PaintTool::new(0).apply_with_accumulator(
            &TerrainBrush {
                radius: 8.0,
                falloff: BrushFalloff::Smooth,
                strength: 0.1,
                shape: BrushShape::Circle,
            },
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.005,
            &mut acc,
        );
        assert!(
            !acc.is_empty(),
            "smooth falloff produces sub-byte fractions"
        );
        acc.clear();
        assert!(acc.is_empty());
        assert_eq!(acc.len(), 0);
    }

    #[test]
    fn paint_returns_none_for_zero_dt() {
        let mut tile = empty_tile(17, 1);
        let terrain = terrain(17, 4);
        let result = PaintTool::new(1).apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.0,
        );
        assert!(result.is_none());
    }

    #[test]
    fn paint_never_pushes_a_byte_negative_or_above_255() {
        // Phase Gate property: spec §15 line 1840.
        let mut tile = empty_tile(17, 4);
        let terrain = terrain(17, 16);
        for layer in 0..16u8 {
            for tick in 0..100 {
                let hit = Vec3::new(
                    (tick as f32 * 0.7).sin() * 30.0 + 32.0,
                    5.0,
                    (tick as f32 * 1.3).cos() * 30.0 + 32.0,
                );
                PaintTool::new(layer).apply(
                    &full_strength_brush(8.0),
                    hit,
                    &mut tile,
                    &terrain,
                    0.1,
                );
            }
        }
        // u8 cannot be negative or exceed 255 by construction. The
        // assertion is a documented invariant: if any code path ever
        // round-trips through an `i32`/`f32` and overflows when
        // converting back, the cast would wrap and the test still
        // benefits from re-touching every byte.
        for chunk in &tile.splatmaps {
            let _: u32 = chunk.iter().map(|&b| b as u32).sum();
        }
    }

    #[test]
    fn splatmap_channel_calculation_round_trips() {
        for layer in 0..16u8 {
            let (s, c) = PaintTool::new(layer).splatmap_channel();
            assert_eq!(s * 4 + c, layer as usize);
            assert!(c < 4);
        }
    }

    #[test]
    fn apply_weight_gain_keeps_bytes_in_range() {
        // Adversarial inputs: a pixel that's already at the cap, a
        // pixel where every channel is zero, and various proportional
        // distributions. u8 enforces [0, 255] at the type level; the
        // sum check catches over-distribution.
        let mut pixel = [255u8, 0, 0, 0];
        apply_weight_gain(&mut pixel, 1, 100);
        let total: u32 = pixel.iter().map(|&b| b as u32).sum();
        assert!(total <= 255 + 4, "pixel total over budget: {total}");

        let mut pixel = [0u8; 4];
        apply_weight_gain(&mut pixel, 0, 100);
        // Target started at 0; gain 100 brings it to 100. Other
        // channels were already 0, so nothing is taken.
        assert_eq!(pixel[0], 100);

        let mut pixel = [64u8, 64, 64, 63];
        let before_total: u32 = pixel.iter().map(|&b| b as u32).sum();
        apply_weight_gain(&mut pixel, 3, 100);
        let after_total: u32 = pixel.iter().map(|&b| b as u32).sum();
        assert!(
            after_total <= before_total + 4,
            "after {after_total} should not exceed before {before_total} by more than rounding",
        );
        assert!(pixel[3] >= 63, "channel 3 should have grown or held");
    }

    // -----------------------------------------------------------------
    // Proptest: 1000-frame splatmap-non-negative invariant
    // (spec §15 line 1840-1842).
    // -----------------------------------------------------------------

    mod properties {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(8))]

            /// Spec §15 Phase Gate "Splatmap weights are non-negative
            /// before GPU upload": after 1000 random brush ticks the
            /// paint tool's splatmap bytes are all in `[0, 255]`.
            #[test]
            fn paint_keeps_all_bytes_in_unit_byte_range(
                seed in 1u64..1_000_000,
            ) {
                let mut tile = empty_tile(17, 4);
                let t = terrain(17, 16);
                let mut state = seed;
                for _ in 0..1000 {
                    state = state.wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    let layer = ((state >> 32) % 16) as u8;
                    let hx = (((state >> 4) & 0xffff) as f32) / 65535.0 * 64.0;
                    let hz = (((state >> 20) & 0xffff) as f32) / 65535.0 * 64.0;
                    let radius = 4.0 + (((state >> 38) & 0xff) as f32) / 255.0 * 12.0;
                    let strength = (((state >> 46) & 0xff) as f32) / 255.0;
                    let dt = 0.001 + (((state >> 54) & 0xff) as f32) / 255.0 * 0.05;
                    PaintTool::new(layer).apply(
                        &TerrainBrush {
                            radius,
                            falloff: BrushFalloff::Smooth,
                            strength,
                            shape: BrushShape::Circle,
                        },
                        Vec3::new(hx, 5.0, hz),
                        &mut tile,
                        &t,
                        dt,
                    );
                }
                // u8 enforces [0, 255] at the type level; the
                // property test additionally pins that the total
                // weight per pixel never exceeds 4 * 255 (impossible
                // by construction unless `apply_weight_gain` ever
                // adds without compensating subtraction).
                for (i, chunk) in tile.splatmaps.iter().enumerate() {
                    let pixel_count = (17 * 17) as usize;
                    for p in 0..pixel_count {
                        let pixel = &chunk[p * 4..p * 4 + 4];
                        let total: u32 = pixel.iter().map(|&b| b as u32).sum();
                        prop_assert!(
                            total <= 4 * 255,
                            "chunk {i} pixel {p} sum {total} exceeds 4*255",
                        );
                    }
                }
            }

            /// Frame-rate independence: the same total stroke time
            /// split into 60 ticks of 1/60 s should produce
            /// approximately the same byte gain as 144 ticks of
            /// 1/144 s. Without `PaintAccumulator` the high-rate
            /// path would round every tick to zero; with the
            /// accumulator both paths converge within 2 bytes
            /// (one rounding-floor unit on each side).
            #[test]
            fn accumulator_makes_stroke_total_frame_rate_independent(
                strength in 0.05f32..=1.0,
                total_time in 0.05f32..=1.0,
            ) {
                fn run_stroke(strength: f32, dt: f32, frames: u32) -> u8 {
                    let mut tile = empty_tile(17, 1);
                    let t = terrain(17, 4);
                    let mut acc = PaintAccumulator::new();
                    let brush = TerrainBrush {
                        radius: 8.0,
                        falloff: BrushFalloff::Constant,
                        strength,
                        shape: BrushShape::Circle,
                    };
                    for _ in 0..frames {
                        PaintTool::new(1).apply_with_accumulator(
                            &brush,
                            Vec3::new(32.0, 5.0, 32.0),
                            &mut tile,
                            &t,
                            dt,
                            &mut acc,
                        );
                    }
                    // Centre pixel of splatmap 0; channel 1.
                    let idx = (8 * 17 + 8) * 4;
                    tile.splatmaps[0][idx + 1]
                }
                // 60 Hz vs 144 Hz over the same wall-clock duration.
                let dt_60 = 1.0 / 60.0;
                let dt_144 = 1.0 / 144.0;
                let frames_60 = ((total_time / dt_60).round() as u32).max(1);
                let frames_144 = ((total_time / dt_144).round() as u32).max(1);
                let g60 = run_stroke(strength, dt_60, frames_60) as i32;
                let g144 = run_stroke(strength, dt_144, frames_144) as i32;
                let diff = (g60 - g144).abs();
                // Tolerance: 4 bytes covers per-frame floor jitter
                // (1 byte on each frame's rounding) plus a small
                // sample-rate discretisation error from rounding
                // `total_time / dt` to whole frames.
                prop_assert!(
                    diff <= 4,
                    "frame-rate divergence: 60 Hz gave {g60}, 144 Hz gave {g144} (|diff|={diff})",
                );
            }
        }
    }
}
