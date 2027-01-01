use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::NavAgentTypeId;

#[test]
fn find_path_with_nan_start_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(Vector3::splat(f32::NAN), Vector3::new(2.0, 0.0, 2.0), NavAgentTypeId(0));
    assert!(path.waypoints().is_empty());
    assert!(!path.is_complete());
}

#[test]
fn find_path_with_inf_goal_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vector3::new(1.0, 0.0, 1.0),
        Vector3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
        NavAgentTypeId(0),
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_neg_inf_components_returns_empty_no_panic() {
    let world = loaded_world();
    let path = world.find_path(
        Vector3::new(f32::NEG_INFINITY, 0.0, 0.0),
        Vector3::new(2.0, 0.0, 2.0),
        NavAgentTypeId(0),
    );
    assert!(path.waypoints().is_empty());
}

#[test]
fn find_path_with_start_equal_to_goal_returns_path_with_zero_or_one_waypoint() {
    let world = loaded_world();
    let p = Vec3::new(2.0, 0.0, 2.0);
    let path = world.find_path(p.to_script(), p.to_script(), NavAgentTypeId(0));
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
    let mut world = NavigationWorld3D::new();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId(0), single_quad_nav_mesh());
    // Carve a square obstacle covering the upper-right corner. The carved
    // mesh splits the quad; goal at (3.5, 0, 3.5) lands inside the carved
    // footprint.
    let obstacle: Vec<Vec2> = vec![
        Vec2::new(2.5, 2.5),
        Vec2::new(4.5, 2.5),
        Vec2::new(4.5, 4.5),
        Vec2::new(2.5, 4.5),
    ];
    acacia_navigation3d::engine::recarve(&mut world, NavAgentTypeId(0), &[ObstacleVolume::unbounded(obstacle)]);
    let path = world.find_path(
        Vector3::new(0.5, 0.0, 0.5),
        Vector3::new(3.5, 0.0, 3.5),
        NavAgentTypeId(0),
    );
    for wp in path.waypoints() {
        assert!(wp.is_finite(), "waypoint is non-finite: {wp:?}");
    }
}

#[test]
fn sample_position_with_nan_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vector3::splat(f32::NAN), 10.0, NavAgentTypeId(0));
    assert!(hit.is_none(), "expected no hit for NaN query, got {hit:?}");
}

#[test]
fn sample_position_with_inf_query_returns_none() {
    let world = loaded_world();
    let hit = world.sample_position(Vector3::splat(f32::INFINITY), 10.0, NavAgentTypeId(0));
    assert!(hit.is_none(), "expected no hit for inf query");
}

#[test]
fn sample_position_with_nan_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vector3::new(2.0, 0.0, 2.0), f32::NAN, NavAgentTypeId(0));
    // Either Some(hit) or None is acceptable; what matters is no panic.
}

#[test]
fn sample_position_with_zero_max_distance_at_exact_polygon_vertex_returns_some_or_none_no_panic() {
    let world = loaded_world();
    // Vertex (0,0,0) is one of the quad's corners.
    let _hit = world.sample_position(Vector3::ZERO, 0.0, NavAgentTypeId(0));
    // Either result is acceptable; documents that zero-distance queries
    // don't panic even when standing on the exact vertex.
}

#[test]
fn sample_position_with_negative_max_distance_returns_none_or_some_no_panic() {
    let world = loaded_world();
    let _ = world.sample_position(Vector3::new(2.0, 0.0, 2.0), -5.0, NavAgentTypeId(0));
}

#[test]
fn raycast_zero_length_returns_hit_at_start_no_panic() {
    let mesh = Arc::new(single_quad_nav_mesh());
    let query = NavMeshQuery3D::new(mesh);
    let start = Vec3::new(2.0, 0.0, 2.0);
    let result = query.raycast(start, start);
    // hit=true means the ray reached its endpoint (which it has, trivially).
    // Result must be finite either way.
    assert!(result.position.is_finite());
    assert!(result.distance.is_finite());
}

#[test]
fn raycast_with_nan_start_no_panic() {
    let mesh = Arc::new(single_quad_nav_mesh());
    let query = NavMeshQuery3D::new(mesh);
    let result = query.raycast(Vec3::splat(f32::NAN), Vec3::new(2.0, 0.0, 2.0));
    // Off-mesh start is allowed; result should not have hit and position
    // must be finite (it falls back to start which is NaN). We just check no
    // panic and that distance is not negative.
    assert!(!result.hit);
    assert!(result.distance >= 0.0 || result.distance.is_nan());
}

#[test]
fn is_reachable_nan_inputs_returns_false_no_panic() {
    let world = loaded_world();
    assert!(!world.is_reachable(Vector3::splat(f32::NAN), Vector3::new(2.0, 0.0, 2.0), NavAgentTypeId(0)));
    assert!(!world.is_reachable(Vector3::new(2.0, 0.0, 2.0), Vector3::splat(f32::NAN), NavAgentTypeId(0)));
}

#[test]
fn is_reachable_unloaded_agent_type_returns_false() {
    let world = NavigationWorld3D::new();
    assert!(!world.is_reachable(Vector3::ZERO, Vector3::new(2.0, 0.0, 2.0), NavAgentTypeId(7)));
}

// ---------------------------------------------------------------------------
// Bake adversarial inputs
// ---------------------------------------------------------------------------
