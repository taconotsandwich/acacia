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
