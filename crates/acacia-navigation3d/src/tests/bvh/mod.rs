use super::*;

fn make_triangle(verts: [u32; 3]) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 3,
        area: 0,
    }
}

#[test]
fn empty_bvh_has_no_nodes() {
    let bvh = NavBvh::build(&[], &[]);
    assert!(bvh.nodes.is_empty());
    assert!(bvh.query_aabb(Vec3::ZERO, Vec3::ONE).is_empty());
    assert!(bvh.query_point(Vec3::ZERO, 1.0).is_empty());
}

#[test]
fn single_polygon_is_a_leaf() {
    let verts = vec![
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];
    let polys = vec![make_triangle([0, 1, 2])];
    let bvh = NavBvh::build(&polys, &verts);
    assert_eq!(bvh.nodes.len(), 1);
    assert_eq!(bvh.nodes[0].polygon_index(), Some(0));
}

#[test]
fn bvh_query_finds_overlapping_polygon() {
    // Four polygons placed at the corners of a 10x10 grid in XZ.
    let verts = vec![
        // First polygon at (0,0)-(2,2).
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 2.0),
        // Second polygon at (8,0)-(10,2).
        Vec3::new(8.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(8.0, 0.0, 2.0),
        // Third polygon at (0,8)-(2,10).
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::new(2.0, 0.0, 8.0),
        Vec3::new(0.0, 0.0, 10.0),
        // Fourth polygon at (8,8)-(10,10).
        Vec3::new(8.0, 0.0, 8.0),
        Vec3::new(10.0, 0.0, 8.0),
        Vec3::new(8.0, 0.0, 10.0),
    ];
    let polys = vec![
        make_triangle([0, 1, 2]),
        make_triangle([3, 4, 5]),
        make_triangle([6, 7, 8]),
        make_triangle([9, 10, 11]),
    ];
    let bvh = NavBvh::build(&polys, &verts);
    // Query a tight AABB around the second polygon.
    let hits = bvh.query_aabb(Vec3::new(8.5, -0.1, 0.5), Vec3::new(9.5, 0.1, 1.5));
    assert_eq!(hits, vec![1]);
}

#[test]
fn point_query_returns_polygons_within_radius() {
    let verts = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(5.0, 0.0, 5.0),
        Vec3::new(6.0, 0.0, 5.0),
        Vec3::new(5.0, 0.0, 6.0),
    ];
    let polys = vec![make_triangle([0, 1, 2]), make_triangle([3, 4, 5])];
    let bvh = NavBvh::build(&polys, &verts);
    let hits = bvh.query_point(Vec3::new(0.5, 0.0, 0.5), 0.5);
    assert_eq!(hits, vec![0]);
}
