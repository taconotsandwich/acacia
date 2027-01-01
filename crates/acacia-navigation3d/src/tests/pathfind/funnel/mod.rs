use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::NavAgentTypeId;

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area: 0,
    }
}

/// Three triangles forming a straight corridor on the XZ plane:
///
///   v0 ---- v1 ---- v3 ---- v5
///   |   t0  |   t1  |   t2  |
///   v2 ---- v4 ---- v6 ---- v7
///
/// Wait - triangles only have 3 vertices. We'll use a sequence of three
/// triangles whose shared edges link them in a strip.
fn straight_corridor_mesh() -> NavMesh3D {
    // Strip of 3 triangles along +X. Each triangle shares an edge with
    // the next.
    //
    //   v0(0,0,0) -- v1(1,0,0) -- v3(2,0,0) -- v5(3,0,0)
    //         t0    /    t1     /    t2
    //   v2(0,0,1) -- v4(1,0,1) -- v6(2,0,1) -- v7(3,0,1)
    //
    // Triangulate as right triangles. Triangle ordering chosen so
    // adjacency edges are easy to identify:
    //   t0: (v0, v1, v2) - shares (v1, v2) with t1
    //   t1: (v1, v4, v2) -- wait, that's the same as t0 in another orientation
    //
    // Simpler: use a fan of triangles all sharing v2.
    // t0: (v0, v1, v2) shares (v1, v2) with t1.
    // t1: (v1, v3, v2) -- but v3 has different z.
    //
    // Cleanest: use a strip:
    //   t0: vertices a,b,c, where (b,c) is shared with t1
    //   t1: vertices c,b,d, where (d,c) is shared with t2
    //   etc.
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0), // 0
        Vec3::new(1.0, 0.0, 0.0), // 1
        Vec3::new(0.0, 0.0, 1.0), // 2
        Vec3::new(1.0, 0.0, 1.0), // 3
        Vec3::new(2.0, 0.0, 0.0), // 4
        Vec3::new(2.0, 0.0, 1.0), // 5
    ];
    // t0 vertices (0,1,2). Shared edge with t1 is (1,2).
    // t1 vertices (1,3,2). Wait - (1,3) shared with t2.
    // Actually let's use:
    //   t0: (0, 1, 2). Edge (1,2) shared with t1.
    //   t1: (1, 3, 2). But we need t1 to share (3, ...) with t2.
    //   Edge (3,1) of t1: shared with what?
    //
    // We need a 3-polygon corridor where each adjacent pair shares an
    // edge. Let's just build a fan: t0-(0,1,2), t1-(1,3,2), t2-(3,5,2)?
    // Edge (2,3) of t1 should match edge (3,2) of t2.
    // t2: (3, 5, 2). Edges of t2 are (3,5), (5,2), (2,3). Yes -- (2,3) reversed.
    let polys = vec![
        make_triangle([0, 1, 2], [NavMeshPolygon3D::SENTINEL, 1, NavMeshPolygon3D::SENTINEL]),
        make_triangle([1, 3, 2], [NavMeshPolygon3D::SENTINEL, 2, 0]),
        make_triangle([3, 5, 2], [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 1]),
    ];
    let area_ids = vec![0u8; 3];
    let bvh = crate::bvh::NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

#[test]
fn funnel_empty_corridor_returns_empty_path() {
    let mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let path = smooth_corridor(&mesh, &Corridor::default(), Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0));
    assert!(path.is_empty());
}

#[test]
fn funnel_single_polygon_emits_start_and_goal() {
    let mesh = straight_corridor_mesh();
    let corridor = Corridor {
        polygons: vec![0],
        cost: 0.0,
    };
    let path = smooth_corridor(&mesh, &corridor, Vec3::new(0.1, 0.0, 0.5), Vec3::new(0.4, 0.0, 0.6));
    let wps = path.waypoints();
    assert_eq!(wps.len(), 2);
    assert!(wps[0].distance(Vector3::new(0.1, 0.0, 0.5)) < 1e-5);
    assert!(wps[1].distance(Vector3::new(0.4, 0.0, 0.6)) < 1e-5);
}

#[test]
fn funnel_on_corridor_within_bounds() {
    // 3-polygon corridor from start near v0 to goal near v5.
    let mesh = straight_corridor_mesh();
    let corridor = Corridor {
        polygons: vec![0, 1, 2],
        cost: 0.0,
    };
    let start = Vec3::new(0.1, 0.0, 0.5);
    let goal = Vec3::new(1.9, 0.0, 0.5);
    let path = smooth_corridor(&mesh, &corridor, start, goal);
    let wps = path.waypoints();
    assert!(!wps.is_empty());
    let bounds_min = Vec3::new(0.0, 0.0, 0.0);
    let bounds_max = Vec3::new(2.0, 0.0, 1.0);
    for wp in wps {
        assert!(
            wp.x >= bounds_min.x - 1e-4 && wp.x <= bounds_max.x + 1e-4,
            "waypoint x out of bounds: {wp:?}"
        );
        assert!(
            wp.z >= bounds_min.z - 1e-4 && wp.z <= bounds_max.z + 1e-4,
            "waypoint z out of bounds: {wp:?}"
        );
    }
    assert!(wps.first().unwrap().distance(start.to_script()) < 1e-4);
    assert!(wps.last().unwrap().distance(goal.to_script()) < 1e-4);
}

/// L-shaped corridor built from three quads: A at (0,0)-(2,2), B at
/// (0,2)-(2,4), C at (2,2)-(4,4). A path from inside A to inside C must
/// detour around the inner corner at (2,0,2); the straight start->goal
/// line leaves the navmesh. SSFA must emit an intermediate waypoint near
/// that corner.
#[test]
fn funnel_emits_apex_on_crossing() {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0), // 0
        Vec3::new(2.0, 0.0, 0.0), // 1
        Vec3::new(2.0, 0.0, 2.0), // 2
        Vec3::new(0.0, 0.0, 2.0), // 3
        Vec3::new(0.0, 0.0, 4.0), // 4
        Vec3::new(2.0, 0.0, 4.0), // 5
        Vec3::new(4.0, 0.0, 2.0), // 6
        Vec3::new(4.0, 0.0, 4.0), // 7
    ];
    // Quad A (CCW from bottom-left): 0,1,2,3. Edges: (0,1),(1,2),(2,3),(3,0).
    // Quad B (CCW from bottom-left): 3,2,5,4. Edges: (3,2),(2,5),(5,4),(4,3).
    //   Shared edge with A: (3,2) reversed of A's (2,3).
    //   Shared edge with C: (2,5).
    // Quad C (CCW from bottom-left): 2,6,7,5. Edges: (2,6),(6,7),(7,5),(5,2).
    //   Shared edge with B: (5,2) reversed of B's (2,5).
    let polys = vec![
        make_quad(
            [0, 1, 2, 3],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                1,
                NavMeshPolygon3D::SENTINEL,
            ],
        ),
        make_quad(
            [3, 2, 5, 4],
            [0, 2, NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL],
        ),
        make_quad(
            [2, 6, 7, 5],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                1,
            ],
        ),
    ];
    let area_ids = vec![0u8; 3];
    let bvh = crate::bvh::NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, area_ids, bvh);

    let corridor = Corridor {
        polygons: vec![0, 1, 2],
        cost: 0.0,
    };
    let start = Vec3::new(1.0, 0.0, 0.5);
    let goal = Vec3::new(3.5, 0.0, 3.5);
    let path = smooth_corridor(&mesh, &corridor, start, goal);
    let wps = path.waypoints();
    // Path must include start, at least one intermediate apex, and goal.
    assert!(wps.len() >= 3, "expected bend waypoint, got {wps:?}");
    // First and last endpoints check out.
    assert!(wps.first().unwrap().distance(start.to_script()) < 1e-4);
    assert!(wps.last().unwrap().distance(goal.to_script()) < 1e-4);
    // Intermediate waypoint should sit near the inner corner at (2, 0, 2).
    let middle = wps[1];
    assert!(
        middle.distance(Vector3::new(2.0, 0.0, 2.0)) < 0.5,
        "expected mid-waypoint near corner, got {middle:?}"
    );
}

fn make_quad(verts: [u32; 4], neighbors: [u32; 4]) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    vertex_indices[3] = verts[3];
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    ns[3] = neighbors[3];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 4,
        area: 0,
    }
}
