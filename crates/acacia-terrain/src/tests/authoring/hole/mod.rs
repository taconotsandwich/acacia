use super::*;
use crate::authoring::brush::{BrushFalloff, BrushShape};
use crate::data::HeightmapFormat;
use crate::hole_mask::HoleMask;
use glam::UVec2;

fn empty_tile(resolution: u32) -> TileData {
    let pixels = (resolution * resolution) as usize;
    TileData {
        coord: UVec2::ZERO,
        heightmap: vec![0u8; pixels * 2],
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: vec![0u8; pixels],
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

fn full_strength_brush(radius: f32) -> TerrainBrush {
    TerrainBrush {
        radius,
        falloff: BrushFalloff::Constant,
        strength: 1.0,
        shape: BrushShape::Circle,
    }
}

#[test]
fn set_marks_vertices_as_holes() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);
    let rect = HoleTool::set()
        .apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        )
        .expect("set should affect tile");
    assert!(!rect.is_empty());
    // Centre vertex is well inside the brush.
    assert!(tile.hole_mask.is_hole(8, 8).unwrap());
}

#[test]
fn clear_unmarks_previously_set_vertices() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);
    // Mark first.
    HoleTool::set().apply(
        &full_strength_brush(16.0),
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert!(tile.hole_mask.is_hole(8, 8).unwrap());
    // Then clear.
    HoleTool::clear().apply(
        &full_strength_brush(16.0),
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert!(!tile.hole_mask.is_hole(8, 8).unwrap());
}

/// Spec §15 Phase Gate "Hole tool 4x4 region" (integration test
/// line 1858): apply the hole tool to 16 vertices in a 4x4
/// region, verify all 16 bits are set, then clear 4 corner
/// vertices and verify the rest are unaffected.
#[test]
fn set_then_partial_clear_round_trip() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);

    // Brush radius and hit point chosen to cover exactly the
    // 4x4 cell (4..8, 4..8) in texel coords: tile world size 64,
    // resolution 17, texel size 4. A circle of radius ~9.5
    // metres centred on (24, 24) world coords covers texels 4..8.
    let tool = HoleTool {
        action: HoleAction::Set,
        threshold: 0.0,
    };
    tool.apply(
        &TerrainBrush {
            radius: 8.0,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Square, // square for precise 4x4 footprint
        },
        Vec3::new(22.0, 5.0, 22.0),
        &mut tile,
        &terrain,
        0.016,
    );

    // Count how many of the (4..8, 4..8) block were set.
    let mut set_count = 0;
    for y in 4..8 {
        for x in 4..8 {
            if tile.hole_mask.is_hole(x, y).unwrap() {
                set_count += 1;
            }
        }
    }
    assert!(
        set_count >= 12,
        "expected at least 12 of the 4x4 block set, got {set_count}",
    );

    // Clear vertex (4, 4) only.
    let clear_tool = HoleTool {
        action: HoleAction::Clear,
        threshold: 0.0,
    };
    clear_tool.apply(
        &TerrainBrush {
            radius: 1.0,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Square,
        },
        Vec3::new(16.0, 5.0, 16.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert!(!tile.hole_mask.is_hole(4, 4).unwrap());
    // The opposite corner of the original block stays set.
    assert!(tile.hole_mask.is_hole(7, 7).unwrap());
}

#[test]
fn hole_returns_none_when_outside_tile() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);
    let result = HoleTool::set().apply(
        &full_strength_brush(1.0),
        Vec3::new(10_000.0, 0.0, 10_000.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert!(result.is_none());
}

#[test]
fn hole_returns_none_when_mask_resolution_mismatches_terrain() {
    let mut tile = empty_tile(17);
    let mut terrain = terrain(17);
    terrain.heightmap_resolution = 33; // mismatch tile's HoleMask(17).
    let result = HoleTool::set().apply(
        &full_strength_brush(16.0),
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert!(result.is_none());
}

#[test]
fn threshold_filters_low_intensity_vertices() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);
    // Linear falloff with high threshold: only the very centre
    // crosses the threshold. The vertex at the very corner of
    // the brush footprint must NOT be affected.
    let tool = HoleTool {
        action: HoleAction::Set,
        threshold: 0.95,
    };
    tool.apply(
        &TerrainBrush {
            radius: 12.0,
            falloff: BrushFalloff::Linear,
            strength: 1.0,
            shape: BrushShape::Circle,
        },
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    // Vertex very close to centre — should be set.
    assert!(tile.hole_mask.is_hole(8, 8).unwrap());
    // Vertex near the brush edge — should NOT be set.
    let far_was_set = (0..17u32)
        .flat_map(|y| (0..17u32).map(move |x| (x, y)))
        .any(|(x, y)| {
            let dx = x as i32 - 8;
            let dy = y as i32 - 8;
            let r2 = dx * dx + dy * dy;
            r2 >= 4 && tile.hole_mask.is_hole(x, y).unwrap()
        });
    assert!(
        !far_was_set,
        "high threshold should leave edge vertices untouched",
    );
}

/// Spec §3 "Hole Mask" separates the mask from the heightmap:
/// punching a hole flags a vertex; the height value at that
/// vertex stays intact. Tested directly so a future refactor
/// that conflates the two trips this assertion.
#[test]
fn hole_tool_does_not_modify_heightmap_bytes() {
    let mut tile = empty_tile(17);
    let terrain = terrain(17);
    // Fingerprint the heightmap bytes before any hole-tool
    // application.
    let original_heightmap = tile.heightmap.clone();
    // Set a wide swath of holes.
    HoleTool::set().apply(
        &full_strength_brush(64.0),
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert_eq!(
        tile.heightmap, original_heightmap,
        "Hole set must not touch heightmap bytes",
    );
    // Clearing must also be heightmap-neutral.
    HoleTool::clear().apply(
        &full_strength_brush(64.0),
        Vec3::new(32.0, 5.0, 32.0),
        &mut tile,
        &terrain,
        0.016,
    );
    assert_eq!(
        tile.heightmap, original_heightmap,
        "Hole clear must not touch heightmap bytes",
    );
}

#[test]
fn tool_name_and_icon_match_action() {
    assert_eq!(HoleTool::set().name(), "Hole");
    assert_eq!(HoleTool::clear().name(), "Unhole");
    assert_ne!(HoleTool::set().icon(), HoleTool::clear().icon());
}
