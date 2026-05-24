//! Tile-aware bake pipeline (wrap-and-split) tests. Bakes a known flat
//! surface via `NavMeshBuilder::bake_tiled` and asserts that the per-tile
//! ATIL blobs are loadable, cover the full mesh, and produce equivalent
//! pathfinding to the single-mesh bake.

use std::sync::Arc;

use acacia_navigation::bake::{
    BakeError, BakeSurface, NavMeshBakeSettings, NavMeshBuilder, TiledBakeOutput,
};
use acacia_navigation::query::NavMeshQuery;
use acacia_navigation::tiled::{
    read_tile, write_tile, NavMeshTile, TileCoord, TiledNavMesh, TiledNavMeshQuery,
    PORTAL_EDGE_EPS,
};
use acacia_navigation::AgentType;
use glam::Vec3;

/// Build a flat 64x64 quad surface at y=0. The bake settings produce a
/// modestly dense mesh so that partitioning at 32m yields multiple polygons
/// per tile.
fn flat_surface(size: f32) -> BakeSurface {
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(size, 0.0, 0.0);
    let v2 = Vec3::new(size, 0.0, size);
    let v3 = Vec3::new(0.0, 0.0, size);
    BakeSurface {
        vertices: vec![v0, v1, v2, v3],
        // Upward-facing winding (right-handed, Y-up).
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn default_bake_settings() -> NavMeshBakeSettings {
    NavMeshBakeSettings {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

fn build_builder_with_flat_surface(size: f32) -> NavMeshBuilder {
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(flat_surface(size));
    builder
}

/// 64m x 64m flat surface tiled at 32m must emit four 2x2 tiles, each with
/// at least one polygon.
#[test]
fn bake_tiled_emits_tiles_for_full_aabb() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let output: TiledBakeOutput = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect("bake_tiled should succeed");

    assert_eq!(output.tile_size, 32.0);
    // 64m / 32m = 2 tiles per axis -> 2*2 = 4 non-empty tiles for a flat
    // surface that fully covers [0, 64) x [0, 64).
    assert_eq!(
        output.tiles.len(),
        4,
        "expected 4 tiles for 64m x 64m bake at 32m, got {} -- keys: {:?}",
        output.tiles.len(),
        output.tiles.keys().collect::<Vec<_>>()
    );
    for x in 0..2 {
        for z in 0..2 {
            let coord = TileCoord::new(x, z);
            let bytes = output
                .tiles
                .get(&coord)
                .unwrap_or_else(|| panic!("missing tile {:?}", coord));
            assert!(!bytes.is_empty(), "tile {:?} produced empty bytes", coord);
            let tile = read_tile(bytes).expect("tile bytes must round-trip");
            assert!(
                tile.polygon_count() > 0,
                "tile {:?} unexpectedly has zero polygons",
                coord
            );
            assert_eq!(tile.coord(), coord);
        }
    }
}

/// The sum of polygons across all tiles must equal the full bake's polygon
/// count. `from_navmesh` keeps each polygon on whichever side its centroid
/// sits, so each polygon ends up in exactly one tile -- the sum is exact.
#[test]
fn bake_tiled_poly_count_sum_equals_full_bake() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let full_mesh = builder.bake(&agent, &settings).expect("full bake");
    let full_polys = full_mesh.polygons().len();

    let output = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect("tiled bake");
    let mut tiled_polys = 0_usize;
    for bytes in output.tiles.values() {
        let tile = read_tile(bytes).expect("tile decode");
        tiled_polys += tile.polygon_count();
    }
    assert_eq!(
        tiled_polys, full_polys,
        "tiled poly count ({}) must equal full bake ({})",
        tiled_polys, full_polys
    );
}

/// Every portal on every tile must reference a corresponding portal on the
/// neighbor tile with matching endpoints within PORTAL_EDGE_EPS.
#[test]
fn bake_tiled_portals_have_matching_endpoints() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let output = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect("tiled bake");

    // Decode every tile up-front so we can index endpoints across the set.
    let mut tiles: std::collections::HashMap<TileCoord, NavMeshTile> =
        std::collections::HashMap::new();
    for (coord, bytes) in &output.tiles {
        let tile = read_tile(bytes).expect("tile decode");
        tiles.insert(*coord, tile);
    }

    // The set of (from_coord, to_coord, edge_a, edge_b) must match a
    // (to_coord, from_coord, edge_b, edge_a) record on the neighbor when
    // PORTAL_EDGE_EPS is the matching tolerance.
    let close =
        |a: Vec3, b: Vec3| -> bool {
            (a.x - b.x).abs() <= PORTAL_EDGE_EPS
                && (a.y - b.y).abs() <= PORTAL_EDGE_EPS
                && (a.z - b.z).abs() <= PORTAL_EDGE_EPS
        };

    let mut total_portals = 0_usize;
    let mut matched_portals = 0_usize;
    for (from_coord, tile) in &tiles {
        for portal in tile.portals() {
            total_portals += 1;
            let neighbor = match tiles.get(&portal.to_tile) {
                Some(n) => n,
                None => {
                    // Portal references a tile that was not emitted; this
                    // would be a partition bug.
                    panic!(
                        "tile {:?} portal points at unemitted neighbor {:?}",
                        from_coord, portal.to_tile
                    );
                }
            };
            let found = neighbor.portals().iter().any(|q| {
                q.to_tile == *from_coord
                    && ((close(q.edge_a, portal.edge_a) && close(q.edge_b, portal.edge_b))
                        || (close(q.edge_a, portal.edge_b) && close(q.edge_b, portal.edge_a)))
            });
            if found {
                matched_portals += 1;
            } else {
                panic!(
                    "portal on tile {:?} (to_tile {:?}, edges {:?} -> {:?}) has no matching record on the neighbor",
                    from_coord, portal.to_tile, portal.edge_a, portal.edge_b
                );
            }
        }
    }
    assert!(total_portals > 0, "expected at least one portal");
    assert_eq!(total_portals, matched_portals);
}

/// `bake_tiled` output for a given tile must agree with a manual
/// `from_navmesh` partition on the same baked source.
#[test]
fn bake_tiled_equals_manual_split() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let full_mesh = builder.bake(&agent, &settings).expect("full bake");
    let output = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect("tiled bake");

    for x in 0..2 {
        for z in 0..2 {
            let coord = TileCoord::new(x, z);
            let bytes = output.tiles.get(&coord).expect("tile must exist");
            let bake_tile = read_tile(bytes).expect("tile decode");
            let manual_tile = NavMeshTile::from_navmesh(&full_mesh, coord, 32.0);
            // Compare polygon count (the polygon partition is deterministic;
            // bytes must also match because we use the same write_tile path).
            assert_eq!(
                bake_tile.polygon_count(),
                manual_tile.polygon_count(),
                "polygon count mismatch at tile {:?}",
                coord
            );
            assert_eq!(
                bake_tile.portals().len(),
                manual_tile.portals().len(),
                "portal count mismatch at tile {:?}",
                coord
            );
            // The serialized bytes must be byte-identical (same write path,
            // same source mesh).
            let manual_bytes = write_tile(&manual_tile);
            assert_eq!(
                bytes.len(),
                manual_bytes.len(),
                "tile byte length mismatch at {:?}",
                coord
            );
            assert_eq!(
                bytes, &manual_bytes,
                "tile bytes differ at {:?}",
                coord
            );
        }
    }
}

/// Round-trip: bake tiled, load all tiles into a `TiledNavMesh`, find a path
/// across the tile set, and compare against the full-mesh path. The path
/// total length must agree to within funnel-smoothing tolerance.
#[test]
fn bake_tiled_load_then_pathfind_matches_full_mesh() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let full_mesh = builder.bake(&agent, &settings).expect("full bake");
    let full_query = NavMeshQuery::new(Arc::new(full_mesh));

    let output = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect("tiled bake");
    let tiled = Arc::new(TiledNavMesh::new(output.tile_size, agent.id));
    for bytes in output.tiles.values() {
        tiled
            .load_tile_from_bytes(bytes)
            .expect("tile must load into TiledNavMesh");
    }
    let tiled_query = TiledNavMeshQuery::new(tiled);

    let start = Vec3::new(2.0, 0.0, 2.0);
    let goal = Vec3::new(60.0, 0.0, 60.0);
    let full_path = full_query.find_path(start, goal);
    let tiled_path = tiled_query.find_path(start, goal);
    assert!(!full_path.waypoints().is_empty(), "full path empty");
    assert!(!tiled_path.waypoints().is_empty(), "tiled path empty");
    assert!(full_path.is_complete(), "full path must be complete");
    assert!(tiled_path.is_complete(), "tiled path must be complete");

    let full_len = full_path.total_length();
    let tiled_len = tiled_path.total_length();
    let rel_err = (tiled_len - full_len).abs() / full_len.max(1e-6);
    assert!(
        rel_err < 0.10,
        "tiled path length {} diverges from full path length {} by {:.2}%",
        tiled_len,
        full_len,
        rel_err * 100.0
    );
}

#[test]
fn bake_tiled_invalid_tile_size_returns_error() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let err = builder
        .bake_tiled(0.0, &agent, &settings)
        .expect_err("tile_size = 0 must be rejected");
    match err {
        BakeError::InvalidSettings { .. } => {}
        other => panic!("expected InvalidSettings, got {:?}", other),
    }
    let err = builder
        .bake_tiled(-1.0, &agent, &settings)
        .expect_err("tile_size < 0 must be rejected");
    assert!(matches!(err, BakeError::InvalidSettings { .. }));
    let err = builder
        .bake_tiled(f32::NAN, &agent, &settings)
        .expect_err("NaN tile_size must be rejected");
    assert!(matches!(err, BakeError::InvalidSettings { .. }));
}

#[test]
fn bake_tiled_empty_mesh_returns_error() {
    // An empty builder has no surfaces, so the underlying `bake` returns
    // `NoGeometry` -- bake_tiled must propagate that rather than producing
    // a phantom empty output.
    let builder = NavMeshBuilder::new();
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let err = builder
        .bake_tiled(32.0, &agent, &settings)
        .expect_err("empty builder must error");
    assert!(matches!(err, BakeError::NoGeometry));
}
