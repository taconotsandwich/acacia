use super::*;
use crate::engine::terrain3d::TerrainDataHandle;

fn noop_lookup<'a>(_: UVec2) -> Option<TileSampleData<'a>> {
    None
}

#[test]
fn world_xz_outside_grid_returns_none() {
    // 2x2 grid of 256m tiles. World position (-100, -100) is below
    // the grid origin and must return no height rather than panicking
    // on the negative-coord branch.
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (-50.0, 500.0), (-100.0, -100.0), noop_lookup);
    assert_eq!(h, None);
}

#[test]
fn world_xz_past_grid_max_returns_none() {
    let h = try_sample_terrain_height_world_xz(
        UVec2::new(2, 2),
        256.0,
        (-50.0, 500.0),
        (10_000.0, 10_000.0),
        noop_lookup,
    );
    assert_eq!(h, None);
}

#[test]
fn world_xz_exactly_on_upper_edge_is_treated_as_oob() {
    // The terrain footprint is half-open [0, grid * size).
    // x = grid.x * tile_world_size lands exactly on the upper
    // edge and must return no height rather than panicking on an
    // out-of-grid index.
    let h = try_sample_terrain_height_world_xz(
        UVec2::new(2, 2),
        256.0,
        (-50.0, 500.0),
        (512.0, 0.0), // 2 * 256 == upper edge in x
        noop_lookup,
    );
    assert_eq!(h, None);
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (-50.0, 500.0), (0.0, 512.0), noop_lookup);
    assert_eq!(h, None);
}

#[test]
fn world_xz_just_inside_upper_edge_is_in_bounds() {
    // A query at (upper_edge - epsilon) must land in tile
    // (grid.x - 1, grid.y - 1) and consult `tile_lookup`.
    let map = build_r16_heightmap(8, u16::MAX);
    let mut visited = false;
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (-50.0, 500.0), (511.999, 511.999), |coord| {
        visited = true;
        assert_eq!(coord, UVec2::new(1, 1));
        Some(TileSampleData {
            heightmap: &map,
            format: HeightmapFormat::R16Unorm,
            hole_mask: None,
            resolution: 8,
        })
    });
    assert!(visited, "tile_lookup must run for in-bounds query");
    assert!((h.unwrap() - 500.0).abs() < 0.01);
}

#[test]
fn world_xz_with_non_finite_inputs_returns_none() {
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (-50.0, 500.0), (f32::NAN, 0.0), noop_lookup);
    assert_eq!(h, None);
    let h =
        try_sample_terrain_height_world_xz(UVec2::new(2, 2), f32::INFINITY, (-50.0, 500.0), (0.0, 0.0), noop_lookup);
    assert_eq!(h, None);
}

#[test]
fn world_xz_with_invalid_height_range_returns_none() {
    // Inverted range -> no height. Without the validation guard
    // the downstream clamp produces NaN, which would corrupt
    // gameplay queries silently.
    let map = build_r16_heightmap(8, u16::MAX);
    let h = try_sample_terrain_height_world_xz(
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
    assert_eq!(h, None);
    // Non-finite range -> no height.
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (f32::NAN, 500.0), (128.0, 128.0), |_| {
        Some(TileSampleData {
            heightmap: &map,
            format: HeightmapFormat::R16Unorm,
            hole_mask: None,
            resolution: 8,
        })
    });
    assert_eq!(h, None);
}

#[test]
fn world_xz_with_zero_grid_returns_none() {
    let h = try_sample_terrain_height_world_xz(UVec2::new(0, 0), 256.0, (-50.0, 500.0), (50.0, 50.0), noop_lookup);
    assert_eq!(h, None);
}

#[test]
fn world_xz_inside_grid_returns_tile_sample() {
    let map = build_r16_heightmap(8, u16::MAX);
    let h = try_sample_terrain_height_world_xz(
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
    assert!((h.unwrap() - 500.0).abs() < 0.01);
}

#[test]
fn world_xz_tile_with_hole_at_sample_returns_none() {
    let map = build_r16_heightmap(8, u16::MAX);
    let mut mask = HoleMask::new(8);
    // Punch every vertex.
    for y in 0..8 {
        for x in 0..8 {
            mask.set_hole(x, y, true).unwrap();
        }
    }
    let h = try_sample_terrain_height_world_xz(UVec2::new(2, 2), 256.0, (-50.0, 500.0), (128.0, 128.0), |coord| {
        assert_eq!(coord, UVec2::new(0, 0));
        Some(TileSampleData {
            heightmap: &map,
            format: HeightmapFormat::R16Unorm,
            hole_mask: Some(&mask),
            resolution: 8,
        })
    });
    assert_eq!(h, None);
}

#[test]
fn world_xz_with_unloaded_tile_returns_none() {
    let h = try_sample_terrain_height_world_xz(
        UVec2::new(2, 2),
        256.0,
        (-50.0, 500.0),
        (128.0, 128.0),
        noop_lookup, // Closure returns None -> tile not streamed.
    );
    assert_eq!(h, None);
}

// ------------------------------------------------------------------
// Regression snapshot — central-difference normals on a
// sinusoidal bump.
// ------------------------------------------------------------------

/// Normal computation snapshot: for a 9x9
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
            let n =
                sample_normal_central_difference(&map, HeightmapFormat::R16Unorm, RES, (MIN_H, MAX_H), TILE_SIZE, x, y);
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
    let n = try_sample_normal_world_xz(UVec2::new(1, 1), 10.0, (0.0, 10.0), (5.0, 5.0), |_coord| {
        Some(TileSampleData {
            heightmap: &heightmap,
            format: HeightmapFormat::R16Unorm,
            hole_mask: Some(&mask),
            resolution,
        })
    })
    .unwrap();
    // Flat surface -> normal points straight up.
    assert!((n - Vec3::Y).length() < 1e-3, "got {n:?}");
}

#[test]
fn sample_normal_world_xz_out_of_bounds_returns_none() {
    let n = try_sample_normal_world_xz(UVec2::new(1, 1), 10.0, (0.0, 10.0), (999.0, 0.0), |_| None);
    assert_eq!(n, None);
}

#[test]
fn sample_normal_world_xz_past_the_grid_on_one_axis_returns_none() {
    let resolution = 4;
    let heightmap = build_r16_heightmap(resolution, 0x8000);
    // A lookup that serves a tile for any coordinate, so only the grid
    // bounds keep the sample off the terrain.
    let lookup = |_coord| {
        Some(TileSampleData {
            heightmap: &heightmap,
            format: HeightmapFormat::R16Unorm,
            hole_mask: None,
            resolution,
        })
    };
    for world_xz in [(15.0, 5.0), (5.0, 25.0)] {
        let n = try_sample_normal_world_xz(UVec2::new(1, 2), 10.0, (0.0, 10.0), world_xz, lookup);
        assert_eq!(n, None, "at {world_xz:?}");
    }
    let inside = try_sample_normal_world_xz(UVec2::new(1, 2), 10.0, (0.0, 10.0), (5.0, 15.0), lookup);
    assert!(inside.is_some());
}

#[test]
fn sample_normal_world_xz_over_hole_returns_none() {
    let resolution = 4;
    let heightmap = build_r16_heightmap(resolution, 0x8000);
    let mut mask = HoleMask::new(resolution);
    mask.set_hole(2, 2, true).unwrap();
    let n = try_sample_normal_world_xz(
        UVec2::new(1, 1),
        10.0,
        (0.0, 10.0),
        (2.0 / 3.0 * 10.0, 2.0 / 3.0 * 10.0),
        |_coord| {
            Some(TileSampleData {
                heightmap: &heightmap,
                format: HeightmapFormat::R16Unorm,
                hole_mask: Some(&mask),
                resolution,
            })
        },
    );
    assert_eq!(n, None);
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
fn try_sample_splat_world_xz_reads_rgba_channels() {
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
    let weights = try_sample_splat_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| {
        Some(TileSplatSample {
            chunks: &chunks,
            resolution,
        })
    })
    .unwrap();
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
fn try_sample_splat_world_xz_handles_multiple_chunks() {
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
    let weights = try_sample_splat_world_xz(UVec2::new(1, 1), 10.0, (5.0, 5.0), |_| {
        Some(TileSplatSample {
            chunks: &chunks,
            resolution,
        })
    })
    .unwrap();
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
fn try_sample_splat_world_xz_out_of_bounds_returns_none() {
    let weights = try_sample_splat_world_xz(UVec2::new(1, 1), 10.0, (999.0, 0.0), |_| None);
    assert_eq!(weights, None);
}

#[test]
fn try_sample_splat_world_xz_rejects_short_chunk() {
    let chunks = vec![vec![0_u8; 3]];
    let weights = try_sample_splat_world_xz(UVec2::new(1, 1), 10.0, (0.0, 0.0), |_| {
        Some(TileSplatSample {
            chunks: &chunks,
            resolution: 1,
        })
    });
    assert_eq!(weights, None);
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

#[test]
fn raycast_starting_within_one_step_above_terrain_hits() {
    let resolution = 4;
    let heightmap = build_r16_heightmap(resolution, 0x8000);
    let mask = HoleMask::new(resolution);
    let surface_y = sample_height_nearest(&heightmap, HeightmapFormat::R16Unorm, resolution, (0.0, 10.0), 1, 1);
    let origin = Vec3::new(5.0, surface_y + 0.15, 5.0);
    let hit = raycast_terrain(
        UVec2::new(1, 1),
        10.0,
        (0.0, 10.0),
        origin,
        Vec3::NEG_Y,
        10.0,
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
    .expect("ray starting 0.15m above terrain must hit within the first step");
    assert!(
        (hit.distance - 0.15).abs() < 0.02,
        "expected hit at distance ~0.15, got {}",
        hit.distance
    );
    assert!(
        (hit.position.y - surface_y).abs() < 0.02,
        "expected hit y ~{surface_y}, got {}",
        hit.position.y
    );
}

#[test]
fn terrain_surface_normal_is_continuous_across_tile_border() {
    use std::collections::BTreeMap;

    use acacia_core::AssetId;
    use acacia_loader::Handle;

    use crate::{Terrain3D, TerrainData, TerrainTile, TerrainTileData, TileState, write_heights_region};

    let res = 17u32;
    let tile_size = 64.0f32;
    let height_range = (0.0f32, 40.0f32);
    let ridge_height = |gx: u32| 20.0 - (gx as f32 - 16.0).abs();

    let make_tile = |coord: UVec2| {
        let mut heights = Vec::with_capacity((res * res) as usize);
        for _y in 0..res {
            for x in 0..res {
                let gx = coord.x * (res - 1) + x;
                heights.push(ridge_height(gx));
            }
        }
        let mut heightmap = vec![0u8; (res * res * 4) as usize];
        write_heights_region(
            &mut heightmap,
            HeightmapFormat::R32Float,
            res,
            height_range,
            crate::TexelRect::full(res),
            &heights,
        );
        let data = crate::engine::terrain3d::new_terrain_tile_data(crate::engine::terrain3d::TerrainTileDataFields {
            coord,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(res),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        });
        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(&handle, data);
        TerrainTile {
            coord,
            state: TileState::Active,
            tile_data: Some(handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        }
    };

    let terrain_data = crate::engine::terrain3d::new_terrain_data(crate::engine::terrain3d::TerrainDataFields {
        grid_size: UVec2::new(2, 1),
        tile_world_size: tile_size,
        height_range,
        heightmap_resolution: res,
        splatmap_resolution: res,
        layers: Vec::new(),
        heightmap_format: HeightmapFormat::R32Float,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tiles: BTreeMap::new(),
    });
    let data_handle = Handle::<TerrainData>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&data_handle);
    acacia_loader::engine::handle_set_loaded(&data_handle, terrain_data);
    let terrain = Terrain3D::default().with_terrain_data_handle(data_handle);
    let tiles = [make_tile(UVec2::new(0, 0)), make_tile(UVec2::new(1, 0))];
    let surface = TerrainSurface::new(&terrain, tiles.iter()).expect("surface");

    let left = surface.normal(Vec3::new(63.99, 0.0, 32.0)).expect("left normal");
    let right = surface.normal(Vec3::new(64.01, 0.0, 32.0)).expect("right normal");
    assert!(
        (left - right).length() < 1e-4,
        "normals must match across the shared seam: left={left:?}, right={right:?}"
    );
    assert!(
        (left - Vec3::Y).length() < 1e-4,
        "symmetric ridge peak on the seam must point straight up: left={left:?}"
    );
}
