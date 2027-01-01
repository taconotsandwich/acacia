//! End-to-end integration tests for the offline baking pipeline. Each test
//! builds a small geometry input, drives the full voxelize -> region ->
//! contour -> mesh -> detail pipeline through [`NavMeshBuilder3D::bake`], and
//! validates the resulting [`NavMesh3D`] against expectations.

use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::ObstacleShape3D;
use acacia_navigation3d::bake::{BakeError3D, BakeObstacle, BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::serialize::{read_nav_mesh, write_nav_mesh};
use glam::Vec3;

/// Build a square XZ quad of `size` meters at world Y=0. Triangles wind so
/// the cross product yields +Y (upward-facing) in glam's right-handed
/// coordinate system, making the quad walkable under the default one-sided
/// slope filter.
fn quad_surface(corner: Vec3, size: f32) -> BakeSurface {
    let v0 = Vec3::new(corner.x, corner.y, corner.z);
    let v1 = Vec3::new(corner.x + size, corner.y, corner.z);
    let v2 = Vec3::new(corner.x + size, corner.y, corner.z + size);
    let v3 = Vec3::new(corner.x, corner.y, corner.z + size);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

/// Settings tuned for the 10x10 flat-quad tests below: cs=1.0 produces ~100
/// cells, so `min_region_area=4` keeps the whole quad in one region without
/// being filtered out.
fn small_grid_settings() -> NavMeshBakeSettings3D {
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

#[test]
fn bake_flat_quad_produces_one_walkable_polygon() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 10.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");
    assert!(!mesh.polygons().is_empty(), "expected at least one polygon, got 0");
    for poly in mesh.polygons() {
        assert_eq!(poly.area, AREA_WALKABLE);
    }
}

#[test]
fn bake_flat_grid_roundtrips_through_anav() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 8.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");

    let bytes = write_nav_mesh(&mesh);
    let restored = read_nav_mesh(&bytes).expect("roundtrip should decode");

    assert_eq!(restored.polygons().len(), mesh.polygons().len());
    assert_eq!(restored.vertices().len(), mesh.vertices().len());
    let (a_min, a_max) = mesh.bounds();
    let (b_min, b_max) = restored.bounds();
    assert!(a_min.abs_diff_eq(b_min, 1e-5));
    assert!(a_max.abs_diff_eq(b_max, 1e-5));
}

#[test]
fn bake_two_disconnected_quads_produces_two_disconnected_regions() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 5.0));
    builder.add_surface(quad_surface(Vec3::new(15.0, 0.0, 0.0), 5.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");
    let query = NavMeshQuery3D::new(Arc::new(mesh));

    let center_a = Vec3::new(2.5, 0.0, 2.5);
    let center_b = Vec3::new(17.5, 0.0, 2.5);
    assert!(
        !query.is_reachable(center_a, center_b),
        "disconnected islands should not be reachable from each other"
    );
}

#[test]
fn bake_with_box_obstacle_carves_nav_mesh() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 10.0));
    // 2x2 m box obstacle centered at (5, 0.5, 5) - the middle of the quad.
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(1.0, 1.0, 1.0),
        },
        transform: (Vector3::new(5.0, 0.5, 5.0), Quaternion::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");
    let query = NavMeshQuery3D::new(Arc::new(mesh));

    // The agent radius is 0.5m, so the carved footprint expands the 1m half-
    // extent box to a 1.5m half-extent box -> world x,z in [3.5, 6.5] is
    // carved. The exact center of the quad should not return a hit.
    let center = Vec3::new(5.0, 0.0, 5.0);
    // The center hit should be at the carved boundary, not at the requested
    // point: sample_position with a small max_distance must fail.
    let hit = query.sample_position(center, 0.5);
    assert!(
        hit.is_none(),
        "obstacle should carve the center column; sample_position returned {hit:?}"
    );
}

#[test]
fn bake_no_geometry_returns_error() {
    let builder = NavMeshBuilder3D::new();
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let err = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).unwrap_err();
    assert!(matches!(err, BakeError3D::NoGeometry));
}

#[test]
fn bake_async_resolves_to_same_result_as_sync() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 8.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();

    let sync_mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("sync bake");
    let mut handle = acacia_navigation3d::engine::builder_bake_async(&builder, &agent, &settings);
    // Poll until ready.
    let start = std::time::Instant::now();
    let async_result = loop {
        if let Some(r) = handle.try_take() {
            break r;
        }
        assert!(start.elapsed().as_secs() < 10, "async bake stalled");
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let async_mesh = async_result.expect("async bake");
    assert_eq!(async_mesh.polygons().len(), sync_mesh.polygons().len());
    let (s_min, s_max) = sync_mesh.bounds();
    let (a_min, a_max) = async_mesh.bounds();
    assert!(s_min.abs_diff_eq(a_min, 1e-5));
    assert!(s_max.abs_diff_eq(a_max, 1e-5));
}
