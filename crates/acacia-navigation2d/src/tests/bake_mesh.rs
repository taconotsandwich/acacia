use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use glam::Vec2;

use super::*;
use crate::query::NavMeshQuery2D;

#[test]
fn splits_thin_polygon_with_many_t_junctions_far_from_origin_without_steiner_vertices() {
    let origin = Vec2::splat(1000.0);
    let step = 1.0 / 1024.0;
    let segments = 18_usize;
    let mut polygons = Vec::with_capacity(segments + 1);

    // A thin triangle whose bottom edge meets 18 smaller triangles along y = 1000.
    // Averaging its 21 boundary vertices in f32 collapses the centroid onto y = 1000.
    let top_tri = vec![
        origin,
        origin + Vec2::new(segments as f32 * step, 0.0),
        origin + Vec2::new((segments / 2) as f32 * step, step),
    ];
    polygons.push((top_tri, 0));

    for i in 0..segments {
        let left = origin + Vec2::new(i as f32 * step, 0.0);
        let right = origin + Vec2::new((i + 1) as f32 * step, 0.0);
        let bottom = origin + Vec2::new((i as f32 + 0.5) * step, -1.0);
        polygons.push((vec![left, bottom, right], 3));
    }

    let input_vertices: Vec<Vec2> = polygons.iter().flat_map(|(pts, _)| pts.iter().copied()).collect();
    let mesh = build_mesh(NavAgentTypeId(0), polygons, 6).expect("thin polygon with seam splits cleanly");

    assert!(mesh.polygons().iter().all(|poly| poly.vertex_indices.len() <= 6));
    assert!(
        mesh.vertices().iter().all(|vertex| input_vertices.contains(vertex)),
        "chord splitting must not synthesize off-grid Steiner vertices"
    );

    let query = NavMeshQuery2D::new(Arc::new(mesh));
    let start = origin + Vec2::new(0.5 * step, -0.5);
    let goal = origin + Vec2::new((segments as f32 - 0.5) * step, -0.5);
    assert!(query.is_reachable(start, goal));
}

#[test]
fn balanced_chord_split_minimizes_pieces_and_respects_max_verts() {
    // Bottom polygon is a 10x10 square with 4 T-junction vertices inserted along
    // its bottom edge, yielding an 8-vertex boundary.
    let mut polygons = vec![(
        vec![
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
        ],
        0,
    )];
    for i in 0..5 {
        let x0 = i as f32 * 2.0;
        let x1 = x0 + 2.0;
        polygons.push((
            vec![
                Vec2::new(x0, -2.0),
                Vec2::new(x1, -2.0),
                Vec2::new(x1, 0.0),
                Vec2::new(x0, 0.0),
            ],
            3,
        ));
    }

    let mesh_six = build_mesh(NavAgentTypeId(0), polygons.clone(), 6).expect("8-gon splits at cap 6");
    let area_zero_six = mesh_six.polygons().iter().filter(|poly| poly.area == 0).count();
    assert_eq!(area_zero_six, 2, "8-gon at max_verts=6 splits into two 5-gons");
    assert!(mesh_six.polygons().iter().all(|poly| poly.vertex_indices.len() <= 6));

    let mesh_tri = build_mesh(NavAgentTypeId(0), polygons, 3).expect("splits down to triangles");
    assert!(mesh_tri.polygons().iter().all(|poly| poly.vertex_indices.len() == 3));
    let area_zero_tri = mesh_tri.polygons().iter().filter(|poly| poly.area == 0).count();
    assert_eq!(area_zero_tri, 6, "8-gon triangulates into n - 2 = 6 triangles");

    // Exact vertex cap boundary (6 vertices at max_verts = 6) must not split.
    let hexagon = vec![
        Vec2::new(1.0, 0.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(3.0, 1.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(1.0, 2.0),
        Vec2::new(0.0, 1.0),
    ];
    let hex_mesh = build_mesh(NavAgentTypeId(0), vec![(hexagon, 0)], 6).expect("6-gon fits max_verts=6");
    assert_eq!(hex_mesh.polygons().len(), 1);

    // Triangle with collinear T-junctions on its closing edge so start = 0 has
    // positive left area and zero right area, requiring chord search to skip it.
    let mut right_zero = vec![(vec![Vec2::new(8.0, 0.0), Vec2::new(4.0, 2.0), Vec2::new(0.0, 0.0)], 0)];
    for i in 0..4 {
        let x0 = i as f32 * 2.0;
        let x1 = x0 + 2.0;
        right_zero.push((
            vec![
                Vec2::new(x0, -2.0),
                Vec2::new(x1, -2.0),
                Vec2::new(x1, 0.0),
                Vec2::new(x0, 0.0),
            ],
            3,
        ));
    }
    let right_zero_mesh = build_mesh(NavAgentTypeId(0), right_zero, 4).expect("skips zero-area right half");
    assert!(
        right_zero_mesh
            .polygons()
            .iter()
            .all(|poly| poly.vertex_indices.len() <= 4)
    );
}

#[test]
fn degenerate_boundary_exceeding_cap_is_rejected_without_looping() {
    let degenerate = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(3.0, 0.0),
    ];
    assert_eq!(
        build_mesh(NavAgentTypeId(0), vec![(degenerate, 0)], 3).err(),
        Some(BakeError2D::InvalidPolygon { index: 0 })
    );
}
