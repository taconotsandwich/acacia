use super::*;
use crate::bake::mesh::PolygonMesh;
use crate::bake::voxelize::{Heightfield, Span};

fn flat_polygon() -> PolygonMesh {
    let verts = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut poly = NavMeshPolygon3D::default();
    poly.vertex_indices[0] = 0;
    poly.vertex_indices[1] = 1;
    poly.vertex_indices[2] = 2;
    poly.vertex_indices[3] = 3;
    poly.vertex_count = 4;
    poly.area = 0;
    PolygonMesh {
        vertices: verts,
        polygons: vec![poly],
        area_ids: vec![0],
    }
}

fn flat_heightfield() -> Heightfield {
    let cs = 1.0;
    let ch = 0.2;
    let width = 4;
    let height = 4;
    let mut spans = vec![Vec::new(); (width * height) as usize];
    for col in spans.iter_mut() {
        col.push(Span {
            smin: 0,
            smax: 0,
            area: 0,
            walkable: true,
        });
    }
    Heightfield {
        width,
        height,
        bmin: Vec3::ZERO,
        bmax: Vec3::new(4.0, 1.0, 4.0),
        cs,
        ch,
        spans,
    }
}

#[test]
fn detail_mesh_for_flat_polygon_has_no_extra_verts() {
    let polymesh = flat_polygon();
    let hf = flat_heightfield();
    let settings = NavMeshBakeSettings3D {
        detail_sample_distance: 1.0,
        detail_sample_max_error: 0.5,
        ..Default::default()
    };
    let detail = build_detail_mesh(&polymesh, &hf, &settings);
    // Detail vertex count should equal corner count when the heightfield
    // is flat enough to satisfy `detail_sample_max_error`.
    assert_eq!(
        detail.detail_vertices.len(),
        polymesh.vertices.len(),
        "expected {} corner verts, got {}",
        polymesh.vertices.len(),
        detail.detail_vertices.len()
    );
    // The detail triangle list should still cover the polygon.
    assert!(!detail.detail_triangles.is_empty());
}

#[test]
fn a_raised_sample_fans_the_polygon_from_its_centroid() {
    let polymesh = flat_polygon();
    let mut hf = flat_heightfield();
    // Raise the floor of column (2, 2) to y = 2.0, past the 0.5 error.
    hf.spans[2 * 4 + 2][0].smax = 10;
    let settings = NavMeshBakeSettings3D {
        detail_sample_distance: 1.0,
        detail_sample_max_error: 0.5,
        ..Default::default()
    };

    let detail = build_detail_mesh(&polymesh, &hf, &settings);

    let mut expected_vertices = polymesh.vertices.clone();
    expected_vertices.push(Vec3::new(2.0, 2.0, 2.0));
    expected_vertices.push(Vec3::new(2.0, 0.0, 2.0));
    assert_eq!(detail.detail_vertices, expected_vertices);
    // The centroid (vertex 5) fans every corner edge, closing back to 0.
    assert_eq!(
        detail.detail_triangles[..4],
        [[5, 0, 1, 0], [5, 1, 2, 0], [5, 2, 3, 0], [5, 3, 0, 0]]
    );
}

#[test]
fn plane_height_follows_a_polygon_that_does_not_start_at_the_origin() {
    // The plane rises 0.5 per metre along z and passes through y = 1 at z = 2.
    let verts = [
        Vec3::new(0.0, 1.0, 2.0),
        Vec3::new(4.0, 1.0, 2.0),
        Vec3::new(4.0, 3.0, 6.0),
    ];

    assert!((sample_polygon_plane_y(&verts, 1.0, 4.0) - 2.0).abs() < 1e-5);
    assert!((sample_polygon_plane_y(&verts, 3.0, 2.0) - 1.0).abs() < 1e-5);
}
