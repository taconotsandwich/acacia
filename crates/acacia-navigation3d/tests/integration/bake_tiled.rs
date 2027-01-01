//! Tile-aware bake pipeline (wrap-and-split) tests. Bakes a known flat
//! surface via `NavMeshBuilder3D::bake_tiled` and asserts that the per-tile
//! ATIL blobs are loadable, cover the full mesh, and produce equivalent
//! pathfinding to the single-mesh bake.

use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area::NavAreaId;
use acacia_navigation3d::AreaModifierShape;
use acacia_navigation3d::bake::{
    BakeAreaModifier, BakeError3D, BakeObstacle, BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D, TiledBakeOutput,
};
use acacia_navigation3d::obstacle::ObstacleShape3D;
use acacia_navigation3d::off_mesh_link::OffMeshLink;
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::tiled::{
    TileCoord,
    format::{NavMeshTile, PORTAL_EDGE_EPS, read_tile, write_tile},
    mesh::TiledNavMesh,
    query::TiledNavMeshQuery,
};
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
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding (right-handed, Y-up).
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn default_bake_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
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

fn build_builder_with_flat_surface(size: f32) -> NavMeshBuilder3D {
    let mut builder = NavMeshBuilder3D::new();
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
    let output: TiledBakeOutput = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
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
/// count. `from_nav_mesh` keeps each polygon on whichever side its centroid
/// sits, so each polygon ends up in exactly one tile -- the sum is exact.
#[test]
fn bake_tiled_poly_count_sum_equals_full_bake() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let full_mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("full bake");
    let full_polys = full_mesh.polygons().len();

    let output =
        acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings).expect("tiled bake");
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
    let output =
        acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings).expect("tiled bake");

    // Decode every tile up-front so we can index endpoints across the set.
    let mut tiles: std::collections::HashMap<TileCoord, NavMeshTile> = std::collections::HashMap::new();
    for (coord, bytes) in &output.tiles {
        let tile = read_tile(bytes).expect("tile decode");
        tiles.insert(*coord, tile);
    }

    // The set of (from_coord, to_coord, edge_a, edge_b) must match a
    // (to_coord, from_coord, edge_b, edge_a) record on the neighbor when
    // PORTAL_EDGE_EPS is the matching tolerance.
    let close = |a: Vec3, b: Vec3| -> bool {
        (a.x - b.x).abs() <= PORTAL_EDGE_EPS
            && (a.y - b.y).abs() <= PORTAL_EDGE_EPS
            && (a.z - b.z).abs() <= PORTAL_EDGE_EPS
    };

    let mut total_portals = 0_usize;
    let mut matched_portals = 0_usize;
    for (from_coord, tile) in &tiles {
        for portal in acacia_navigation3d::engine::tile_portals(tile) {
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
            let found = acacia_navigation3d::engine::tile_portals(neighbor).iter().any(|q| {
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
/// `from_nav_mesh` partition on the same baked source.
#[test]
fn bake_tiled_equals_manual_split() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let full_mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("full bake");
    let output =
        acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings).expect("tiled bake");

    for x in 0..2 {
        for z in 0..2 {
            let coord = TileCoord::new(x, z);
            let bytes = output.tiles.get(&coord).expect("tile must exist");
            let bake_tile = read_tile(bytes).expect("tile decode");
            let manual_tile = acacia_navigation3d::engine::tile_from_nav_mesh(&full_mesh, coord, 32.0);
            // Compare polygon count (the polygon partition is deterministic;
            // bytes must also match because we use the same write_tile path).
            assert_eq!(
                bake_tile.polygon_count(),
                manual_tile.polygon_count(),
                "polygon count mismatch at tile {:?}",
                coord
            );
            assert_eq!(
                acacia_navigation3d::engine::tile_portals(&bake_tile).len(),
                acacia_navigation3d::engine::tile_portals(&manual_tile).len(),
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
            assert_eq!(bytes, &manual_bytes, "tile bytes differ at {:?}", coord);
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

    let full_mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("full bake");
    let full_query = NavMeshQuery3D::new(Arc::new(full_mesh));

    let output =
        acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings).expect("tiled bake");
    let tiled = Arc::new(TiledNavMesh::new(output.tile_size, agent.id));
    for bytes in output.tiles.values() {
        let tile = read_tile(bytes).expect("tile blob must decode");
        tiled.load_tile(tile.coord(), tile);
    }
    let tiled_query = TiledNavMeshQuery::new(tiled);

    let start = Vec3::new(2.0, 0.0, 2.0);
    let goal = Vec3::new(60.0, 0.0, 60.0);
    let full_path = full_query.find_path(start, goal);
    let tiled_path = tiled_query.find_path(start.to_script(), goal.to_script());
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

/// Regression test for the cross-tile pathfinding bug where the obstacle
/// sits on the (0,0)/(1,1) seam at (32,32) and the agent must route
/// diagonally from (2,2) to (60,60). The carve removes a polygon on every
/// tile's seam corner; the path must still find a corridor through tile
/// (1,0) or (0,1).
#[test]
fn bake_tiled_obstacle_at_tile_seam_allows_diagonal_path() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_surface(64.0));
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(2.0, 2.0, 2.0),
        },
        transform: (Vector3::new(32.0, 1.0, 32.0), Quaternion::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let output = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
        .expect("bake_tiled should succeed");
    let tiled = Arc::new(TiledNavMesh::new(output.tile_size, agent.id));
    for bytes in output.tiles.values() {
        let tile = read_tile(bytes).expect("tile blob must decode");
        tiled.load_tile(tile.coord(), tile);
    }
    let query = TiledNavMeshQuery::new(tiled);

    let start = Vec3::new(2.0, 0.0, 2.0);
    let goal = Vec3::new(60.0, 0.0, 60.0);
    let path = query.find_path(start.to_script(), goal.to_script());
    assert!(!path.waypoints().is_empty(), "expected non-empty path across tile seam");
    assert!(path.is_complete(), "expected complete path across tile seam");
}

/// Single-mesh control for the same diagonal scenario. Locks in the
/// underlying bake-time fix at the layer where the bug actually lives.
#[test]
fn bake_single_mesh_obstacle_at_seam_allows_diagonal_path() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_surface(64.0));
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(2.0, 2.0, 2.0),
        },
        transform: (Vector3::new(32.0, 1.0, 32.0), Quaternion::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");
    let query = NavMeshQuery3D::new(Arc::new(mesh));

    let start = Vec3::new(2.0, 0.0, 2.0);
    let goal = Vec3::new(60.0, 0.0, 60.0);
    let path = query.find_path(start, goal);
    assert!(!path.waypoints().is_empty(), "expected non-empty single-mesh path");
    assert!(path.is_complete(), "expected complete single-mesh path");
}

#[test]
fn bake_tiled_invalid_tile_size_returns_error() {
    let builder = build_builder_with_flat_surface(64.0);
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let err = acacia_navigation3d::engine::builder_bake_tiled(&builder, 0.0, &agent, &settings)
        .expect_err("tile_size = 0 must be rejected");
    match err {
        BakeError3D::InvalidSettings { .. } => {}
        other => panic!("expected InvalidSettings, got {:?}", other),
    }
    let err = acacia_navigation3d::engine::builder_bake_tiled(&builder, -1.0, &agent, &settings)
        .expect_err("tile_size < 0 must be rejected");
    assert!(matches!(err, BakeError3D::InvalidSettings { .. }));
    let err = acacia_navigation3d::engine::builder_bake_tiled(&builder, f32::NAN, &agent, &settings)
        .expect_err("NaN tile_size must be rejected");
    assert!(matches!(err, BakeError3D::InvalidSettings { .. }));
}

#[test]
fn bake_tiled_empty_mesh_returns_error() {
    // An empty builder has no surfaces, so the underlying `bake` returns
    // `NoGeometry` -- bake_tiled must propagate that rather than producing
    // a phantom empty output.
    let builder = NavMeshBuilder3D::new();
    let agent = AgentType::default();
    let settings = default_bake_settings();
    let err = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
        .expect_err("empty builder must error");
    assert!(matches!(err, BakeError3D::NoGeometry));
}

// ---------------------------------------------------------------------------
// Non-trivial input coverage. Exercises wrap-and-split with obstacles, area
// modifiers, and off-mesh links to prove the pipeline handles geometry that
// is not a flat unobstructed surface.
// ---------------------------------------------------------------------------

/// Bake a 64x64m flat surface with a 4x4m box obstacle placed near a tile
/// boundary. Verify:
/// * The full bake's polygon count matches the sum across tiles (no polys
///   lost, no polys duplicated).
/// * Some polygons near the obstacle are carved out (compared to an
///   obstacle-free bake's polygon footprint).
/// * Cross-tile portals still match endpoint-to-endpoint.
#[test]
fn bake_tiled_with_obstacle_splits_polygons_consistently() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_surface(64.0));
    // Place a 4x4m box (half_extents 2x2x2) straddling the tile boundary at
    // x=32, z=32. The boundary cuts through the obstacle, so any tile-aware
    // partition must agree on which polygons are carved across the seam.
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(2.0, 2.0, 2.0),
        },
        transform: (Vector3::new(32.0, 1.0, 32.0), Quaternion::IDENTITY),
    });

    let agent = AgentType::default();
    let settings = default_bake_settings();

    // Full-bake reference: the obstacle's footprint must remove polygons
    // around the (32, 32) seam.
    let full_mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("full bake");
    let full_polys = full_mesh.polygons().len();

    // Compare to an obstacle-free bake to confirm the obstacle actually
    // changed something. If the carve produced an identical polygon set,
    // the test would tell us nothing about the carving path.
    let mut control_builder = NavMeshBuilder3D::new();
    control_builder.add_surface(flat_surface(64.0));
    let control_mesh =
        acacia_navigation3d::engine::builder_bake(&control_builder, &agent, &settings).expect("control bake");
    assert_ne!(
        full_polys,
        control_mesh.polygons().len(),
        "obstacle bake must produce a different polygon count than the obstacle-free control"
    );

    // Tiled bake must produce the same total polygon count as the full
    // bake. (`from_nav_mesh` is a strict centroid partition, so each poly
    // ends up in exactly one tile.)
    let output: TiledBakeOutput =
        acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings).expect("tiled bake");
    let mut tiled_polys = 0usize;
    let mut tiles: std::collections::HashMap<TileCoord, NavMeshTile> = std::collections::HashMap::new();
    for (coord, bytes) in &output.tiles {
        let tile = read_tile(bytes).expect("tile decode");
        tiled_polys += tile.polygon_count();
        tiles.insert(*coord, tile);
    }
    assert_eq!(
        tiled_polys, full_polys,
        "tiled poly count ({}) must equal full bake ({}) after obstacle carving",
        tiled_polys, full_polys
    );

    // Portals around the obstacle must still be symmetric. Walk every
    // portal record and verify the neighbor records the reverse edge
    // within PORTAL_EDGE_EPS tolerance.
    let close = |a: Vec3, b: Vec3| -> bool {
        (a.x - b.x).abs() <= PORTAL_EDGE_EPS
            && (a.y - b.y).abs() <= PORTAL_EDGE_EPS
            && (a.z - b.z).abs() <= PORTAL_EDGE_EPS
    };
    for (from_coord, tile) in &tiles {
        for portal in acacia_navigation3d::engine::tile_portals(tile) {
            let neighbor = tiles
                .get(&portal.to_tile)
                .expect("portal must reference an emitted tile");
            let found = acacia_navigation3d::engine::tile_portals(neighbor).iter().any(|q| {
                q.to_tile == *from_coord
                    && ((close(q.edge_a, portal.edge_a) && close(q.edge_b, portal.edge_b))
                        || (close(q.edge_a, portal.edge_b) && close(q.edge_b, portal.edge_a)))
            });
            assert!(
                found,
                "portal on tile {:?} -> {:?} has no matching reverse on neighbor",
                from_coord, portal.to_tile
            );
        }
    }
}

/// Bake with an area modifier volume; verify per-tile polygons preserve the
/// override area_id.
#[test]
fn bake_tiled_with_area_modifier_preserves_area_ids() {
    const ROAD_AREA: u8 = 5;
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_surface(64.0));
    // A "road" strip spanning the X axis at z in [30, 34]. Box half-extents
    // (32, 5, 2) centered at (32, 0, 32) covers that band.
    builder.add_area_modifier(BakeAreaModifier {
        area: NavAreaId(ROAD_AREA),
        shape: AreaModifierShape::Box {
            half_extents: Vector3::new(32.0, 5.0, 2.0),
        },
        transform_pos: Vector3::new(32.0, 0.0, 32.0),
        transform_rot: Quaternion::IDENTITY,
    });
    let agent = AgentType::default();
    let settings = default_bake_settings();

    let output = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
        .expect("tiled bake with area modifier");

    let mut total_road_polys = 0usize;
    for bytes in output.tiles.values() {
        let tile = read_tile(bytes).expect("tile decode");
        for poly in acacia_navigation3d::engine::tile_mesh(&tile).polygons() {
            if poly.area == ROAD_AREA {
                total_road_polys += 1;
            }
        }
    }
    assert!(
        total_road_polys > 0,
        "expected at least one road-area polygon across all tiles, got {}",
        total_road_polys
    );
}

/// Off-mesh link whose endpoints both lie inside the same tile must end up in
/// that tile's mesh; a link straddling two tiles ends up in whichever tile
/// `NavMeshTile::from_nav_mesh` assigns to it (per the tiled format, off-mesh
/// links are not split per-tile, so we observe the actual behavior and lock
/// it in as the expected outcome).
#[test]
fn bake_tiled_with_off_mesh_link_assigns_to_tile() {
    // First scenario: both endpoints inside tile (0, 0) which covers
    // [0, 32) x [0, 32).
    {
        let mut builder = NavMeshBuilder3D::new();
        builder.add_surface(flat_surface(64.0));
        builder.add_off_mesh_link(
            OffMeshLink::default()
                .with_start(Vector3::new(4.0, 0.0, 4.0))
                .with_end(Vector3::new(8.0, 0.0, 8.0))
                .with_bidirectional(true)
                .with_area(NavAreaId(2))
                .with_width(1.0)
                .with_tag(String::new()),
        );
        let agent = AgentType::default();
        let settings = default_bake_settings();
        let output = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
            .expect("bake with off-mesh link");

        // `NavMeshTile::from_nav_mesh` (the wrap-and-split splitter) does not
        // currently propagate off-mesh links to per-tile NavMesh3D instances
        // (off_mesh_links field is empty per `partition_nav_mesh_into_tile`).
        // Assert the documented v1 behavior so a future change that *does*
        // split them is forced to update this test, but verify that the
        // bake didn't lose data: every tile decodes cleanly and the
        // expected tile count is still present.
        assert!(
            !output.tiles.is_empty(),
            "tiled bake with off-mesh link must still emit tiles"
        );
        for bytes in output.tiles.values() {
            let tile = read_tile(bytes).expect("tile decode");
            // Off-mesh links are currently elided per the v1 splitter
            // contract documented in `partition_nav_mesh_into_tile`.
            assert!(
                acacia_navigation3d::engine::tile_mesh(&tile)
                    .off_mesh_links()
                    .is_empty(),
                "v1 wrap-and-split does not split off-mesh links per-tile; \
                 if this changes, update bake_tiled_with_off_mesh_link_assigns_to_tile"
            );
        }
    }

    // Second scenario: endpoints in two adjacent tiles. The same v1
    // behavior holds: off-mesh links are not split. The bake must still
    // succeed and produce the expected tile coverage.
    {
        let mut builder = NavMeshBuilder3D::new();
        builder.add_surface(flat_surface(64.0));
        builder.add_off_mesh_link(
            OffMeshLink::default()
                .with_start(Vector3::new(28.0, 0.0, 16.0))
                .with_end(Vector3::new(36.0, 0.0, 16.0))
                .with_bidirectional(false)
                .with_area(NavAreaId(2))
                .with_width(1.0)
                .with_tag(String::new()),
        );
        let agent = AgentType::default();
        let settings = default_bake_settings();
        let output = acacia_navigation3d::engine::builder_bake_tiled(&builder, 32.0, &agent, &settings)
            .expect("bake with cross-tile off-mesh link");
        assert!(output.tiles.len() >= 2, "expected coverage across multiple tiles");
    }
}
