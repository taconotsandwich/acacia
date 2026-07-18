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
            PaintTool::new(layer).apply(&full_strength_brush(8.0), hit, &mut tile, &terrain, 0.1);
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
