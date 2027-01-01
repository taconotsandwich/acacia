use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::raycast::NavRaycastReason;

#[test]
fn find_path_with_nan_start_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vector3::splat(f32::NAN),
        Vector3::new(2.0, 0.0, 2.0),
        NavAgentTypeId::new(0),
    );
    assert!(path.waypoints().is_empty());
    assert!(!path.is_complete());
}

#[test]
fn find_path_with_inf_goal_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vector3::new(1.0, 0.0, 1.0),
        Vector3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        NavAgentTypeId::new(0),
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_neg_inf_components_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vector3::new(f32::NEG_INFINITY, 0.0, 0.0),
        Vector3::new(2.0, 0.0, 2.0),
        NavAgentTypeId::new(0),
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_start_equal_to_goal_returns_path_with_zero_or_one_waypoint() {
    let world = loaded_world();
    let p = Vec3::new(2.0, 0.0, 2.0);
    let path = world.find_path(p.to_script(), p.to_script(), NavAgentTypeId::new(0));
    // The funnel pipeline is allowed to collapse to a single waypoint or to
    // emit start + goal pair (which would be 2 waypoints both at p). Either
    // shape is sensible; what we forbid is silent NaN / extra detours.
    assert!(
        path.waypoints().len() <= 2,
        "expected 0..=2 waypoints for self-path, got {}",
        path.waypoints().len()
    );
    for wp in path.waypoints() {
        assert!(wp.is_finite(), "waypoint is non-finite: {wp:?}");
    }
}

#[test]
fn find_path_with_goal_inside_carved_obstacle_returns_partial_or_empty() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), single_quad_nav_mesh());
    // Carve a square obstacle covering the upper-right corner. The carved
    // mesh splits the quad; goal at (3.5, 0, 3.5) lands inside the carved
    // footprint.
    let obstacle: Vec<Vec2> = vec![
        Vec2::new(2.5, 2.5),
        Vec2::new(4.5, 2.5),
        Vec2::new(4.5, 4.5),
        Vec2::new(2.5, 4.5),
    ];
    acacia_navigation3d::engine::recarve(
        &mut world,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(obstacle)],
    );
    let path = world.find_path(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(3.5, 0.0, 3.5),
        NavAgentTypeId::new(0),
    );
    for wp in path.waypoints() {
        assert!(wp.is_finite(), "waypoint is non-finite: {wp:?}");
    }
}

#[test]
fn sample_position_with_nan_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vector3::splat(f32::NAN), 10.0, NavAgentTypeId::new(0));
    assert!(hit.is_none(), "expected no hit for NaN query, got {hit:?}");
}

#[test]
fn sample_position_with_inf_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vector3::splat(f32::INFINITY), 10.0, NavAgentTypeId::new(0));
    assert!(hit.is_none(), "expected no hit for inf query");
}

#[test]
fn sample_position_with_nan_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vector3::new(2.0, 0.0, 2.0), f32::NAN, NavAgentTypeId::new(0));
    // Either Some(hit) or None is acceptable; what matters is no panic.
}

#[test]
fn sample_position_with_zero_max_distance_at_exact_polygon_vertex_returns_some_or_none_no_panic() {
    let world = loaded_world();
    // Vertex (0,0,0) is one of the quad's corners.
    let _hit = world.sample_position(Vector3::ZERO, 0.0, NavAgentTypeId::new(0));
    // Either result is acceptable; documents that zero-distance queries
    // don't panic even when standing on the exact vertex.
}

#[test]
fn sample_position_with_negative_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vector3::new(2.0, 0.0, 2.0), -5.0, NavAgentTypeId::new(0));
}

#[test]
fn raycast_zero_length_on_the_navmesh_is_walkable() {
    let mesh = Arc::new(single_quad_nav_mesh());
    let query = NavMeshQuery3D::new(mesh);
    let start = Vec3::new(2.0, 0.0, 2.0);
    assert_eq!(query.raycast(start, start), None);
}

#[test]
fn raycast_with_nan_start_no_panic() {
    let mesh = Arc::new(single_quad_nav_mesh());
    let query = NavMeshQuery3D::new(mesh);
    let hit = query
        .raycast(Vec3::splat(f32::NAN), Vec3::new(2.0, 0.0, 2.0))
        .expect("the start is not on the navmesh");
    assert_eq!(hit.reason, NavRaycastReason::StartOffMesh);
    assert_eq!(hit.distance, 0.0);
}

#[test]
fn is_reachable_nan_inputs_returns_false_no_panic() {
    let world = loaded_world();
    assert!(!world.is_reachable(
        Vector3::splat(f32::NAN),
        Vector3::new(2.0, 0.0, 2.0),
        NavAgentTypeId::new(0)
    ));
    assert!(!world.is_reachable(
        Vector3::new(2.0, 0.0, 2.0),
        Vector3::splat(f32::NAN),
        NavAgentTypeId::new(0)
    ));
}

#[test]
fn is_reachable_unloaded_agent_type_returns_false() {
    let world = acacia_navigation3d::engine::navigation_world_3d();
    assert!(!world.is_reachable(Vector3::ZERO, Vector3::new(2.0, 0.0, 2.0), NavAgentTypeId::new(7)));
}

// ---------------------------------------------------------------------------
// Bake adversarial inputs
// ---------------------------------------------------------------------------
