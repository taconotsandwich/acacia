use super::*;
use crate::bvh::NavBvh;
use acacia_core::engine::ToGlam;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;

/// One 4 m square at y = 0 covering x and z in [0, 4], with no neighbours, so
/// every edge is a navmesh boundary.
fn square_query() -> NavMeshQuery3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices,
        vertex_count: 4,
        area: AREA_WALKABLE,
        ..Default::default()
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE], bvh);
    NavMeshQuery3D::new(Arc::new(mesh))
}

fn assert_vec3_near(actual: Vec3, expected: Vec3) {
    assert!(
        (actual - expected).length() < 1e-5,
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn sample_position_snaps_an_outside_point_to_the_nearest_edge() {
    let query = square_query();

    let below = query
        .sample_position(Vec3::new(2.0, 0.0, -1.0), 2.0)
        .expect("the bottom edge is 1 m away");
    assert_vec3_near(below.position.to_glam(), Vec3::new(2.0, 0.0, 0.0));
    assert!((below.distance - 1.0).abs() < 1e-5, "distance {}", below.distance);

    let right = query
        .sample_position(Vec3::new(5.0, 0.0, 2.0), 2.0)
        .expect("the right edge is 1 m away");
    assert_vec3_near(right.position.to_glam(), Vec3::new(4.0, 0.0, 2.0));
    assert!((right.distance - 1.0).abs() < 1e-5, "distance {}", right.distance);
}

#[test]
fn closest_point_on_a_segment_interpolates_its_height() {
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(4.0, 2.0, 0.0);

    // (1, 3) projects a quarter of the way along a -> b.
    assert_vec3_near(closest_point_on_segment_xz(a, b, (1.0, 3.0)), Vec3::new(1.0, 0.5, 0.0));
    // Past b the point clamps to b, height included.
    assert_vec3_near(closest_point_on_segment_xz(a, b, (9.0, 1.0)), b);
}

#[test]
fn raycast_leaving_through_the_far_edge_stops_on_it() {
    let query = square_query();

    let hit = query
        .raycast(Vec3::new(2.0, 0.0, 1.0), Vec3::new(2.0, 0.0, 10.0))
        .expect("the ray leaves the navmesh");

    assert_eq!(hit.reason, NavRaycastReason::Edge);
    assert_vec3_near(hit.point.to_glam(), Vec3::new(2.0, 0.0, 4.0));
    assert_vec3_near(hit.normal.to_glam(), Vec3::Z);
    assert!((hit.distance - 3.0).abs() < 1e-5, "distance {}", hit.distance);
}

#[test]
fn a_walkable_ray_has_no_hit_and_one_from_off_the_mesh_stops_at_its_start() {
    let query = square_query();

    assert_eq!(query.raycast(Vec3::new(1.0, 0.0, 1.0), Vec3::new(3.0, 0.0, 3.0)), None);

    let start = Vector3::new(20.0, 0.0, 1.0);
    assert_eq!(
        query.raycast(start.to_glam(), Vec3::new(2.0, 0.0, 1.0)),
        Some(NavRaycastHit3D::at_start(start, NavRaycastReason::StartOffMesh))
    );
}

#[test]
fn the_nearest_walkable_point_skips_blocked_areas() {
    let mut query = square_query();
    let above = Vec3::new(2.0, 1.0, 2.0);
    assert_vec3_near(
        query.nearest_walkable(above).expect("the square is below"),
        Vec3::new(2.0, 0.0, 2.0),
    );
    assert_eq!(query.nearest_walkable(Vec3::new(20.0, 0.0, 2.0)), None);

    query.set_area_cost(AREA_WALKABLE, 0.0);
    assert_eq!(query.nearest_walkable(above), None);
}

/// Two triangles of the square from (0, 0) to (4, 4), sharing the diagonal from
/// (4, 0) to (0, 4).
fn split_square_query() -> NavMeshQuery3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let triangle = |corners: [u32; 3], shared_edge: usize, neighbor: u32| {
        let mut polygon = NavMeshPolygon3D {
            vertex_indices: [NavMeshPolygon3D::SENTINEL; 6],
            neighbors: [NavMeshPolygon3D::SENTINEL; 6],
            vertex_count: 3,
            area: AREA_WALKABLE,
        };
        polygon.vertex_indices[..3].copy_from_slice(&corners);
        polygon.neighbors[shared_edge] = neighbor;
        polygon
    };
    let polygons = vec![triangle([0, 1, 3], 1, 1), triangle([1, 2, 3], 2, 0)];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE; 2], bvh);
    NavMeshQuery3D::new(Arc::new(mesh))
}

#[test]
fn a_ray_that_starts_or_ends_on_a_shared_edge_is_walkable() {
    let query = split_square_query();
    let shared = Vec3::new(2.0, 0.0, 2.0);
    for other in [
        Vec3::new(3.0, 0.0, 3.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(3.0, 0.0, 1.0),
    ] {
        assert_eq!(query.raycast(shared, other), None, "from the edge to {other:?}");
        assert_eq!(query.raycast(other, shared), None, "from {other:?} to the edge");
    }
    let hit = query
        .raycast(shared, Vec3::new(9.0, 0.0, 2.0))
        .expect("the square ends at x = 4");
    assert_vec3_near(hit.point.to_glam(), Vec3::new(4.0, 0.0, 2.0));
    assert_vec3_near(hit.normal.to_glam(), Vec3::X);
}
