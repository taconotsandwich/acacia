use super::*;
use crate::authoring::brush::{BrushFalloff, BrushShape};
use crate::hole_mask::HoleMask;
use acacia_core::HeightmapFormat;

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
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: std::collections::BTreeMap::new(),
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
        .apply(&unit_brush(8.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 0.1)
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
    LowerTool.apply(&unit_brush(8.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 0.1);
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
    LowerTool.apply(&unit_brush(64.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 1.0);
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
    let result = RaiseTool.apply(&unit_brush(16.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 0.0);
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
    let spike_before = sample_height_nearest(&tile.heightmap, terrain.heightmap_format, 9, terrain.height_range, 4, 4);

    SmoothTool.apply(&unit_brush(64.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 1.0);

    let spike_after = sample_height_nearest(&tile.heightmap, terrain.heightmap_format, 9, terrain.height_range, 4, 4);
    assert!(
        spike_after < spike_before,
        "smooth should reduce spike: before={spike_before}, after={spike_after}",
    );
}

#[test]
fn smooth_tool_moves_a_texel_toward_its_neighbour_average_by_strength_times_dt() {
    let mut tile = flat_tile(9, u16::MAX / 4);
    let terrain = terrain(9);
    let spike_idx = (4 * 9 + 4) * 2;
    tile.heightmap[spike_idx..spike_idx + 2].copy_from_slice(&u16::MAX.to_le_bytes());
    let height = |tile: &TerrainTileData, x: u32, y: u32| {
        sample_height_nearest(&tile.heightmap, terrain.heightmap_format, 9, terrain.height_range, x, y)
    };
    let (flat, spike) = (height(&tile, 0, 0), height(&tile, 4, 4));
    let average = (8.0 * flat + spike) / 9.0;

    // A constant brush has intensity 1 inside its radius, so the blend
    // is strength * dt = 0.5.
    SmoothTool.apply(&unit_brush(64.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 0.5);

    let expected = spike + (average - spike) * 0.5;
    let after = height(&tile, 4, 4);
    assert!((after - expected).abs() < 1e-3, "expected {expected}, got {after}");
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
        .apply(&unit_brush(20.0), Vec3::new(32.0, 0.0, 32.0), &mut tile, &terrain, 1.0)
        .expect("noise should affect the tile");
    assert!(!rect.is_empty());
    assert_ne!(tile.heightmap, original, "noise tool should mutate the heightmap");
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
    let pattern = StampPattern::new(vec![5.0; 16], 4).expect("4x4 stamp of 5.0 should construct");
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
    assert!((h - 5.0).abs() < 1e-3, "centre texel should equal stamp value, got {h}",);
}

#[test]
fn stamp_tool_respects_brush_radius() {
    // A stamp pattern of all 5.0 should not affect texels outside
    // the brush radius, even though the stamp UV mapping would
    // otherwise reach them.
    let resolution = 65u32;
    let terrain = r32_terrain(resolution, (-100.0, 100.0));
    let mut tile = flat_r32_tile(resolution, 0.0);
    let pattern = StampPattern::new(vec![5.0; 16], 4).expect("4x4 stamp of 5.0 should construct");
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
    let pattern = StampPattern::new(vec![0.0, 1.0, 1.0, 0.0], 2).expect("2x2 diagonal stamp should construct");
    assert!((pattern.sample(0.0, 0.0) - 0.0).abs() < 1e-5);
    assert!((pattern.sample(1.0, 0.0) - 1.0).abs() < 1e-5);
    assert!((pattern.sample(0.0, 1.0) - 1.0).abs() < 1e-5);
    assert!((pattern.sample(1.0, 1.0) - 0.0).abs() < 1e-5);
    assert!((pattern.sample(0.5, 0.5) - 0.5).abs() < 1e-5, "centre should be 0.5");
    // Out-of-range UVs clamp to edge values, not zero.
    assert!((pattern.sample(-1.0, 0.0) - 0.0).abs() < 1e-5);
    assert!((pattern.sample(2.0, 0.0) - 1.0).abs() < 1e-5);
}

#[test]
fn stamp_pattern_keeps_its_heights_and_resolution() {
    let heights = vec![0.5, -2.0, 3.0, 4.25];
    let pattern = StampPattern::new(heights.clone(), 2).expect("2x2 stamp constructs");
    assert_eq!(pattern.heights(), heights.as_slice());
    assert_eq!(pattern.resolution(), 2);
}

#[test]
fn stamp_pattern_rejects_invalid_input() {
    assert_eq!(
        StampPattern::new(vec![1.0; 4], 0).unwrap_err(),
        StampError::ZeroResolution
    );
    assert!(matches!(
        StampPattern::new(vec![1.0; 5], 2).unwrap_err(),
        StampError::LengthMismatch { got: 5, resolution: 2 }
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
    RaiseTool.apply(&unit_brush(16.0), Vec3::new(32.0, 5.0, 32.0), &mut tile, &terrain, 0.1);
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
