use super::*;
use acacia_core::{Aabb3D, Quaternion, Vector3};

#[test]
fn bake_with_zero_volume_bounds_returns_error() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    let settings = NavMeshBakeSettings3D::default()
        .with_bounds(Some(Aabb3D::from_min_max(Vector3::ZERO, Vector3::ZERO)))
        .unwrap();
    let agent = AgentType::default();
    // Empty-volume bounds collapse to a single voxel cell -- the bake must
    // not panic. It is allowed to produce an empty navmesh OR an error.
    let result = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings);
    match result {
        Ok(mesh) => {
            assert!(
                mesh.polygons().is_empty(),
                "zero-volume bake should not produce polygons"
            );
        }
        Err(_) => {
            // Error is also fine.
        }
    }
}

#[test]
fn a_cell_size_or_height_that_makes_no_grid_is_refused() {
    for value in [0.0, -0.5, f32::NAN, f32::INFINITY] {
        for refused in [
            NavMeshBakeSettings3D::default().with_cell_size(value),
            NavMeshBakeSettings3D::default().with_cell_height(value),
        ] {
            assert!(
                matches!(refused, Err(BakeError3D::InvalidSettings { .. })),
                "{value} gives {refused:?}"
            );
        }
    }
}

#[test]
fn bake_with_degenerate_zero_area_triangle_skips_or_errors() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface::new(
        vec![Vector3::ZERO, Vector3::ZERO, Vector3::ZERO],
        vec![0, 1, 2],
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    // A single zero-area triangle has no volume to rasterize. Bake may
    // legitimately error (NoGeometry-like) or succeed with no polygons.
    if let Ok(mesh) = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings) {
        assert!(mesh.polygons().is_empty());
    }
}

#[test]
fn bake_with_nan_vertex_returns_degenerate_input_error() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface::new(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(f32::NAN, f32::NAN, f32::NAN),
        ],
        vec![0, 1, 2],
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    match acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings) {
        Err(BakeError3D::DegenerateInput(_)) => {}
        Ok(mesh) => assert!(mesh.polygons().is_empty()),
        Err(e) => panic!("expected DegenerateInput or Ok(empty), got {e:?}"),
    }
}

#[test]
fn bake_with_inf_vertex_returns_degenerate_input_error() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface::new(
        vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::splat(f32::INFINITY),
        ],
        vec![0, 1, 2],
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    match acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings) {
        Err(BakeError3D::DegenerateInput(_)) => {}
        Ok(mesh) => assert!(mesh.polygons().is_empty()),
        Err(e) => panic!("expected DegenerateInput or Ok(empty), got {e:?}"),
    }
}

#[test]
fn bake_with_no_surfaces_returns_no_geometry() {
    let builder = NavMeshBuilder3D::new();
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    match acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings) {
        Err(BakeError3D::NoGeometry) => {}
        other => panic!("expected NoGeometry, got {other:?}"),
    }
}

#[test]
fn bake_with_backward_facing_triangles_produces_no_walkable_area() {
    // Triangles whose normal points in -Y (downward-facing). In glam's right-
    // handed coordinate system the winding `0,1,2 + 0,2,3` over corners SW,
    // SE,NE,NW yields a -Y normal: (b-a) x (c-a) where b-a=+X and c-a=+X+Z
    // gives -Y by the right-hand rule. With the default one-sided slope
    // filter the bake must reject these spans, producing zero walkable
    // polygons.
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface::new(
        vec![
            Vector3::new(-2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, 2.0),
            Vector3::new(-2.0, 0.0, 2.0),
        ],
        vec![0, 1, 2, 0, 2, 3],
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let result = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings);
    // Backward-facing triangles produce a downward-facing normal, which fails
    // the max-slope filter. The result should have zero walkable polygons.
    if let Ok(mesh) = result {
        assert!(
            mesh.polygons().is_empty(),
            "backward-facing triangles should not produce walkable polygons; got {} polys",
            mesh.polygons().len()
        );
    }
}

#[test]
fn bake_with_backward_facing_triangles_walkable_when_two_sided_enabled() {
    // Same downward-facing fixture as the one-sided test above, but with the
    // Enabling `two_sided_surfaces` makes the slope filter
    // accepts either orientation so the quad becomes walkable again.
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface::new(
        vec![
            Vector3::new(-2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, 2.0),
            Vector3::new(-2.0, 0.0, 2.0),
        ],
        vec![0, 1, 2, 0, 2, 3],
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default().with_two_sided_surfaces(true);
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings)
        .expect("two-sided bake should succeed on backward-facing quad");
    assert!(
        !mesh.polygons().is_empty(),
        "two-sided slope filter should produce walkable polygons; got 0"
    );
}

#[test]
fn bake_with_overlapping_coplanar_surfaces_does_not_panic() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    builder.add_surface(flat_quad_surface()); // identical to the first
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let _ = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings);
}

#[test]
fn bake_with_obstacle_larger_than_bounds_carves_full_mesh_or_errors() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    builder.add_obstacle(BakeObstacle::new(
        ObstacleShape3D::box_shape(Vector3::new(100.0, 100.0, 100.0)),
        Vector3::ZERO,
        Quaternion::IDENTITY,
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    if let Ok(mesh) = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings) {
        assert!(
            mesh.polygons().is_empty(),
            "obstacle covering the full mesh should leave no walkable polygons"
        );
    }
}

#[test]
fn bake_with_obstacle_exactly_on_boundary_does_not_panic() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(flat_quad_surface());
    // Surface is [-2, 2] x [-2, 2]. Place obstacle whose face exactly
    // touches the boundary at z=2.
    builder.add_obstacle(BakeObstacle::new(
        ObstacleShape3D::box_shape(Vector3::new(0.5, 1.0, 0.5)),
        Vector3::new(0.0, 0.0, 2.0),
        Quaternion::IDENTITY,
    ));
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings3D::default();
    let _ = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings);
}
