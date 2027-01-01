//! [`NavMeshAreaModifier`] applies an area override to navmesh cells that
//! fall inside its volume. Verify that the override is reflected in the
//! baked polygon `area` field and that pathfinding then steers toward the
//! cheaper area.

use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::AgentType;
use acacia_navigation::area::NavAreaId;
use acacia_navigation3d::AreaModifierShape;
use acacia_navigation3d::bake::{BakeAreaModifier, BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use glam::Vec3;

fn quad_surface() -> BakeSurface {
    // 10x10 quad centered on the origin (XZ).
    let v0 = Vec3::new(-5.0, 0.0, -5.0);
    let v1 = Vec3::new(5.0, 0.0, -5.0);
    let v2 = Vec3::new(5.0, 0.0, 5.0);
    let v3 = Vec3::new(-5.0, 0.0, 5.0);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system;
        // (v2-v0) x (v1-v0) yields +Y so the quad is walkable under the
        // default one-sided slope filter.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn bake_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 0.5,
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
fn area_modifier_applies_area_to_overlapping_cells() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface());
    // Box volume covering roughly the central 6x6 patch (Y is large to be
    // sure the floor cells fall inside).
    builder.add_area_modifier(BakeAreaModifier {
        area: NavAreaId(3),
        shape: AreaModifierShape::Box {
            half_extents: Vector3::new(3.0, 5.0, 3.0),
        },
        transform_pos: Vector3::new(0.0, 0.0, 0.0),
        transform_rot: Quaternion::IDENTITY,
    });
    let agent = AgentType::default();
    let mesh =
        acacia_navigation3d::engine::builder_bake(&builder, &agent, &bake_settings()).expect("bake should succeed");

    // At least one polygon should carry area 3 (the modifier area).
    let any_area_three = mesh.polygons().iter().any(|p| p.area == 3);
    assert!(
        any_area_three,
        "expected at least one polygon with area=3 after modifier bake; got areas {:?}",
        mesh.polygons().iter().map(|p| p.area).collect::<Vec<_>>()
    );
}

#[test]
fn area_modifier_routes_path_through_cheap_road() {
    // Bake a flat 10x10 quad with a "road" area (cost 0.1) running through
    // the middle. With area 0's cost bumped to 5.0 the pathfinder should
    // prefer the central road.
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface());
    builder.add_area_modifier(BakeAreaModifier {
        area: NavAreaId(3),
        shape: AreaModifierShape::Box {
            half_extents: Vector3::new(5.0, 5.0, 1.0),
        },
        transform_pos: Vector3::new(0.0, 0.0, 0.0),
        transform_rot: Quaternion::IDENTITY,
    });
    let agent = AgentType::default();
    let mesh =
        acacia_navigation3d::engine::builder_bake(&builder, &agent, &bake_settings()).expect("bake should succeed");

    let mut query = NavMeshQuery3D::new(Arc::new(mesh));
    query.set_area_cost(0, 5.0);
    query.set_area_cost(3, 0.1);

    let start = Vec3::new(-4.0, 0.0, 0.0);
    let goal = Vec3::new(4.0, 0.0, 0.0);
    let path = query.find_path(start, goal);
    assert!(!path.waypoints().is_empty(), "expected a non-empty path; got empty");
    // The cheapest route passes straight across the road. Verify the
    // path hugs the centerline (|z| stays small).
    for wp in path.waypoints() {
        assert!(
            wp.z.abs() < 1.5,
            "expected path through road (|z| < 1.5); got waypoint {wp:?}"
        );
    }
}
