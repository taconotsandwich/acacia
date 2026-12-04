use super::*;
use crate::bake::contour::{Contour, ContourSet, OUTSIDE_REGION};
use crate::bake::voxelize::CompactHeightfield;

fn simple_chf() -> CompactHeightfield {
    CompactHeightfield {
        width: 4,
        height: 4,
        bmin: Vec3::ZERO,
        cs: 1.0,
        ch: 0.2,
        cells: vec![(0, 0); 16],
        spans: Vec::new(),
    }
}

fn square_contour(area_id: u8, region_id: u16) -> Contour {
    Contour {
        region_id,
        area_id,
        vertices: vec![
            [0, 0, 0, OUTSIDE_REGION as i32],
            [4, 0, 0, OUTSIDE_REGION as i32],
            [4, 0, 4, OUTSIDE_REGION as i32],
            [0, 0, 4, OUTSIDE_REGION as i32],
        ],
    }
}

#[test]
fn triangulate_square_contour_into_one_polygon_after_merge() {
    let chf = simple_chf();
    let contours = ContourSet {
        contours: vec![square_contour(0, 1)],
    };
    let settings = NavMeshBakeSettings3D::default();
    let mesh = build_polygon_mesh(&contours, &chf, &settings);
    // Square should triangulate to two triangles that merge into a single
    // quad with 4 vertices.
    assert_eq!(
        mesh.polygons.len(),
        1,
        "expected 1 polygon, got {}",
        mesh.polygons.len()
    );
    assert_eq!(mesh.polygons[0].vertex_count, 4);
    // Vertex array should contain the 4 square corners.
    assert_eq!(mesh.vertices.len(), 4);
}

#[test]
fn polygon_adjacency_is_symmetric() {
    // Two adjacent 4x4 squares: A = (0..4)x(0..4), B = (4..8)x(0..4).
    // They share the edge x=4, z in [0..4].
    let chf = CompactHeightfield {
        width: 8,
        height: 4,
        bmin: Vec3::ZERO,
        cs: 1.0,
        ch: 0.2,
        cells: vec![(0, 0); 32],
        spans: Vec::new(),
    };
    let contours = ContourSet {
        contours: vec![
            Contour {
                region_id: 1,
                area_id: 0,
                vertices: vec![
                    [0, 0, 0, OUTSIDE_REGION as i32],
                    [4, 0, 0, 2],
                    [4, 0, 4, 2],
                    [0, 0, 4, OUTSIDE_REGION as i32],
                ],
            },
            Contour {
                region_id: 2,
                area_id: 0,
                vertices: vec![
                    [4, 0, 0, 1],
                    [8, 0, 0, OUTSIDE_REGION as i32],
                    [8, 0, 4, OUTSIDE_REGION as i32],
                    [4, 0, 4, 1],
                ],
            },
        ],
    };
    let settings = NavMeshBakeSettings3D::default();
    let mesh = build_polygon_mesh(&contours, &chf, &settings);
    // Two quads, each with 4 vertices and adjacent to the other.
    assert_eq!(mesh.polygons.len(), 2);
    // Find the shared edge in each polygon.
    let a = &mesh.polygons[0];
    let b = &mesh.polygons[1];
    let mut a_to_b = false;
    let mut b_to_a = false;
    for n in &a.neighbors {
        if *n == 1 {
            a_to_b = true;
        }
    }
    for n in &b.neighbors {
        if *n == 0 {
            b_to_a = true;
        }
    }
    assert!(
        a_to_b,
        "polygon 0 should list polygon 1 as a neighbor; got {:?}",
        a.neighbors
    );
    assert!(
        b_to_a,
        "polygon 1 should list polygon 0 as a neighbor; got {:?}",
        b.neighbors
    );
}

#[test]
fn a_clockwise_turn_of_exactly_the_tolerance_still_counts_as_convex() {
    // The corner at (1, 0) turns clockwise with an XZ cross product of exactly
    // -1e-5; every other corner turns counter-clockwise.
    let verts = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, -1e-5),
        Vec3::new(2.0, 0.0, 2.0),
        Vec3::new(0.0, 0.0, 2.0),
    ];
    assert!(polygon_is_convex_xz(&[0, 1, 2, 3, 4], &verts));
}
