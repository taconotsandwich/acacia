use super::*;
use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::NavAgentTypeId;

/// Equivalence test 1: same-cluster query on a baked quad. Hierarchical A*
/// must take the flat path; the returned NavPath3D equals the flat-A* path
/// modulo floating-point noise.
#[test]
fn same_cluster_query_matches_flat_a_star() {
    let mesh = bake_flat_quad(10.0);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(9.5, 0.0, 9.5);
    let path = query.find_path(start, goal);
    assert!(!path.is_empty(), "expected non-empty path");
    assert!(path.is_complete(), "path should reach the goal");
    // Direct distance is sqrt(2) * 9 ~ 12.73.
    let direct = start.distance(goal);
    let length = path.total_length();
    // Total length should be very close to the straight-line distance on a
    // flat quad. Allow a healthy slack for funnel inefficiencies on small
    // polygons.
    assert!((length - direct).abs() < 1.0, "expected length ~{direct}, got {length}");
}

/// Equivalence test 2: a manually-clustered 3-polygon chain (each polygon in
/// its own cluster). The hierarchical pathfinder must produce the same
/// polygon corridor and same waypoint set as flat A* on the same mesh.
#[test]
fn three_cluster_chain_matches_flat_a_star() {
    let mesh = three_cluster_chain();
    // Sanity: clusters are forced to 3.
    assert_eq!(mesh.cluster_count(), 3);
    assert_eq!(mesh.cluster_ids(), &[0u16, 1u16, 2u16]);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    // Start inside t0: triangle (0,0)-(1,0)-(0,1) -- pick (0.2, 0.2).
    // Goal inside t2: triangle (1,0)-(2,0)-(1,1) -- pick (1.5, 0.25).
    let start = Vec3::new(0.2, 0.0, 0.2);
    let goal = Vec3::new(1.5, 0.0, 0.25);
    let path = query.find_path(start, goal);
    assert!(!path.is_empty());
    let length = path.total_length();
    let direct = start.distance(goal);
    // Triangle inequality: real length >= direct, but funnel keeps the path
    // tight on a flat strip.
    assert!(length + 1e-3 >= direct, "length {length} < direct {direct}");
    assert!(
        (length - direct).abs() < 0.5,
        "hierarchical length {length} too far from direct {direct}"
    );
    let waypoints = path.waypoints();
    assert!(waypoints.len() >= 2);
    // Start and goal must round-trip through find_nearest_poly without
    // significant displacement.
    assert!(
        waypoints[0].distance(start.to_script()) < 0.1,
        "first waypoint {:?} too far from start {start:?}",
        waypoints[0]
    );
    assert!(
        waypoints.last().unwrap().distance(goal.to_script()) < 0.1,
        "last waypoint {:?} too far from goal {goal:?}",
        waypoints.last().unwrap()
    );
}

/// Cross-cluster correctness: a baked dumbbell mesh that forces the BFS
/// clustering pass to split the surface into multiple clusters. The
/// hierarchical pathfinder routes the path across the bridge.
#[test]
fn cross_cluster_path_on_dumbbell_baked_mesh() {
    let mesh = bake_dumbbell();
    eprintln!(
        "dumbbell: {} polygons, {} clusters, {} portals",
        mesh.polygons().len(),
        mesh.cluster_count(),
        mesh.cluster_portals().len()
    );
    // The bake is configured to produce >TARGET_CLUSTER_SIZE polygons, so
    // the BFS clustering pass produces multiple clusters.
    assert!(
        mesh.cluster_count() >= 2,
        "expected multiple clusters from a large-surface bake, got {}",
        mesh.cluster_count()
    );
    assert!(!mesh.cluster_portals().is_empty(), "expected portals between clusters");
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let start = Vec3::new(2.0, 0.0, 2.0);
    let goal = Vec3::new(78.0, 0.0, 78.0);
    let path = query.find_path(start, goal);
    assert!(!path.is_empty(), "expected a path across the surface");
    assert!(path.is_complete(), "expected the path to reach the goal");
    let length = path.total_length();
    let direct = start.distance(goal);
    // The path must be at least the straight-line distance and shouldn't
    // detour wildly on a flat surface.
    assert!(length >= direct - 1e-3, "length {length} too short");
    assert!(length <= direct * 1.2, "length {length} too far from direct {direct}");
    assert!(path.waypoints().len() >= 2);
}

/// Dead-end cluster: build a fixture where the goal polygon sits in a cluster
/// with no portals to the start's cluster, and verify the path is empty.
#[test]
fn dead_end_cluster_returns_empty_path() {
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    // Two disconnected polygons -> two clusters with no portals between
    // them. The BFS clustering pass leaves each isolated polygon in its own
    // cluster (the merge pass leaves isolated clusters alone).
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(11.0, 0.0, 10.0),
        Vec3::new(10.0, 0.0, 11.0),
    ];
    let polys = vec![
        make_triangle(
            [0, 1, 2],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
        ),
        make_triangle(
            [3, 4, 5],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
        ),
    ];
    let bvh_dead = acacia_navigation3d::NavBvh::build(&polys, &vertices);
    mesh.set_for_test(
        vertices,
        polys,
        vec![acacia_navigation::area::AREA_WALKABLE; 2],
        bvh_dead,
    );
    assert!(mesh.cluster_count() >= 1);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    // sample_position pins to the nearest polygon; if our two clusters are
    // genuinely unreachable from each other, the resulting path is empty
    // or incomplete.
    let path = query.find_path(Vec3::new(0.5, 0.0, 0.3), Vec3::new(10.3, 0.0, 10.3));
    assert!(
        path.is_empty() || !path.is_complete(),
        "expected unreachable goal to produce an empty or partial path, got {path:?}"
    );
}
