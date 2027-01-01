//! Smoke test that exercises the baking + pathfinding stack end-to-end. Bake
//! a flat quad, then run `NavMeshQuery3D::find_path` between two interior
//! points and assert the result is a complete, non-empty path. This is the
//! phase-gate-adjacent test that proves the two halves of the navigation
//! system integrate.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_navigation::agent_type::AgentType;
use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use glam::Vec3;

#[test]
fn bake_flat_grid_yields_walkable_via_query() {
    // 10x10 flat quad.
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(10.0, 0.0, 0.0);
    let v2 = Vec3::new(10.0, 0.0, 10.0);
    let v3 = Vec3::new(0.0, 0.0, 10.0);
    let surface = BakeSurface::new(
        vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system.
        vec![0, 2, 1, 0, 3, 2],
    );
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(surface);
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default()
        .with_cell_size(1.0)
        .unwrap()
        .with_min_region_area(4)
        .with_merge_region_area(8);
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("bake should succeed");
    let query = NavMeshQuery3D::new(Arc::new(mesh));

    let start = Vec3::new(1.5, 0.0, 1.5);
    let goal = Vec3::new(8.5, 0.0, 8.5);
    let path = query.find_path(start, goal);
    assert!(
        !path.waypoints().is_empty(),
        "expected non-empty path between {start:?} and {goal:?}"
    );
    assert!(
        path.is_complete(),
        "expected complete path, got waypoints={:?}",
        path.waypoints()
    );
}
