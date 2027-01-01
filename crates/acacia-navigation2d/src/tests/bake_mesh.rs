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
    let mesh = build_mesh(NavAgentTypeId::new(0), polygons, 6).expect("thin polygon with seam splits cleanly");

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

    let mesh_six = build_mesh(NavAgentTypeId::new(0), polygons.clone(), 6).expect("8-gon splits at cap 6");
    let area_zero_six = mesh_six.polygons().iter().filter(|poly| poly.area == 0).count();
    assert_eq!(area_zero_six, 2, "8-gon at max_verts=6 splits into two 5-gons");
    assert!(mesh_six.polygons().iter().all(|poly| poly.vertex_indices.len() <= 6));

    let mesh_tri = build_mesh(NavAgentTypeId::new(0), polygons, 3).expect("splits down to triangles");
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
    let hex_mesh = build_mesh(NavAgentTypeId::new(0), vec![(hexagon, 0)], 6).expect("6-gon fits max_verts=6");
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
    let right_zero_mesh = build_mesh(NavAgentTypeId::new(0), right_zero, 4).expect("skips zero-area right half");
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
        build_mesh(NavAgentTypeId::new(0), vec![(degenerate, 0)], 3).err(),
        Some(BakeError2D::InvalidPolygon { index: 0 })
    );
}

fn square(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

#[test]
fn seam_vertices_on_vertical_and_right_to_left_edges_join_the_polygons_beside_them() {
    // The middle square meets two squares along its right edge and two along
    // its top edge, which runs from x = 2 down to x = 0.
    let polygons = vec![
        (square(Vec2::ZERO, Vec2::splat(2.0)), 0),
        (square(Vec2::new(2.0, 0.0), Vec2::new(4.0, 1.0)), 3),
        (square(Vec2::new(2.0, 1.0), Vec2::new(4.0, 2.0)), 3),
        (square(Vec2::new(0.0, 2.0), Vec2::new(1.0, 4.0)), 3),
        (square(Vec2::new(1.0, 2.0), Vec2::new(2.0, 4.0)), 3),
    ];

    let mesh = build_mesh(NavAgentTypeId::new(0), polygons, 6).expect("the squares form a mesh");

    let middle = mesh
        .polygons()
        .iter()
        .find(|polygon| polygon.area == 0)
        .expect("the middle square is kept");
    let outline: Vec<Vec2> = middle
        .vertex_indices
        .iter()
        .map(|&vertex| mesh.vertices()[vertex as usize])
        .collect();
    assert_eq!(
        outline,
        [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(1.0, 2.0),
            Vec2::new(0.0, 2.0),
        ]
    );
    assert!(
        middle
            .neighbors
            .iter()
            .filter(|&&neighbor| neighbor != crate::nav_mesh::NavMeshPolygon2D::SENTINEL)
            .count()
            == 4,
        "each half of a split edge has its own neighbour"
    );
}

#[test]
fn the_x_range_of_an_edge_reaches_past_both_ends_by_the_margin_and_no_further() {
    let reach = 1024.0 * X_RANGE_MARGIN;
    let left_to_right =
        [-4.0 * reach, -reach, -0.5 * reach, 0.0, 512.0, 1024.0, 2048.0].map(|x| Vec2::new(x as f32, 7.0));
    assert_eq!(vertices_in_x_range(&left_to_right, 0.0, 1024.0), &left_to_right[1..6]);

    let right_to_left =
        [-2048.0, -1024.0, -512.0, 0.0, 0.5 * reach, reach, 4.0 * reach].map(|x| Vec2::new(x as f32, 7.0));
    assert_eq!(vertices_in_x_range(&right_to_left, 0.0, -1024.0), &right_to_left[1..6]);
}
