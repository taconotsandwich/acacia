use super::*;

const WALL: u32 = NavMeshPolygon2D::SENTINEL;

fn square(min: Vec2, size: f32) -> Vec<Vec2> {
    vec![
        min,
        min + Vec2::new(size, 0.0),
        min + Vec2::splat(size),
        min + Vec2::new(0.0, size),
    ]
}

fn build(polygons: &[(Vec<Vec2>, u8)]) -> Result<NavMesh2D, BakeError2D> {
    NavMesh2D::from_convex_polygons(NavAgentTypeId::new(7), polygons)
}

/// Unit squares covering `[0, 10]²`; the square at column `c`, row `r` is
/// polygon `r * 10 + c`.
fn grid() -> NavMesh2D {
    let squares: Vec<_> = (0..10)
        .flat_map(|row| (0..10).map(move |column| (square(Vec2::new(column as f32, row as f32), 1.0), 0)))
        .collect();
    build(&squares).expect("the grid is valid")
}

#[test]
fn shared_edges_weld_vertices_and_link_neighbors() {
    let mesh = build(&[(square(Vec2::ZERO, 1.0), 0), (square(Vec2::X, 1.0), 3)]).unwrap();

    assert_eq!(mesh.agent_type_id(), NavAgentTypeId::new(7));
    assert_eq!(mesh.vertices().len(), 6);
    // A's right edge, (1, 0) to (1, 1), is B's left edge the other way.
    assert_eq!(mesh.polygons()[0].neighbors.as_slice(), &[WALL, 1, WALL, WALL]);
    assert_eq!(mesh.polygons()[1].neighbors.as_slice(), &[WALL, WALL, WALL, 0]);
    assert_eq!(mesh.polygons()[1].area, 3);
    assert_eq!(mesh.bounds(), (Vec2::ZERO, Vec2::new(2.0, 1.0)));
    assert_eq!(mesh.component_of(0), mesh.component_of(1));
    assert_eq!(mesh.component_of(2), WALL);
}

#[test]
fn separate_polygons_get_separate_components() {
    let mesh = build(&[
        (square(Vec2::ZERO, 1.0), 0),
        (square(Vec2::new(5.0, 0.0), 1.0), 0),
        (square(Vec2::new(5.0, 1.0), 1.0), 0),
    ])
    .unwrap();

    assert_eq!(mesh.component_of(0), 0);
    assert_eq!(mesh.component_of(1), 1);
    assert_eq!(mesh.component_of(2), 1);
}

#[test]
fn rejects_invalid_polygons() {
    let mut clockwise = square(Vec2::ZERO, 1.0);
    clockwise.reverse();
    let concave = vec![
        Vec2::ZERO,
        Vec2::new(2.0, 0.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(1.0, 0.5),
        Vec2::new(0.0, 2.0),
    ];
    let repeated = vec![Vec2::ZERO, Vec2::X, Vec2::X, Vec2::ONE, Vec2::Y];
    let invalid = |index| Some(BakeError2D::InvalidPolygon { index });
    let apart = square(Vec2::new(5.0, 0.0), 1.0);

    assert_eq!(build(&[]).err(), Some(BakeError2D::NoWalkableArea));
    assert_eq!(build(&[(clockwise, 0)]).err(), invalid(0));
    assert_eq!(build(&[(concave, 0)]).err(), invalid(0));
    assert_eq!(build(&[(vec![Vec2::ZERO, Vec2::X], 0)]).err(), invalid(0));
    assert_eq!(build(&[(apart, 0), (repeated, 0)]).err(), invalid(1));
    assert_eq!(
        build(&[(vec![Vec2::ZERO, Vec2::X, Vec2::new(f32::NAN, 1.0)], 0)]).err(),
        invalid(0)
    );
    assert_eq!(build(&[(square(Vec2::ZERO, 1.0), MAX_AREAS as u8)]).err(), invalid(0));
    assert_eq!(
        build(&[(square(Vec2::ZERO, 1.0), 0), (square(Vec2::ZERO, 1.0), 0)]).err(),
        invalid(1)
    );
    assert_eq!(
        build(&[(vec![Vec2::ZERO, Vec2::X, Vec2::new(2.0, 0.0)], 0)]).err(),
        invalid(0)
    );
}

#[test]
fn accepts_small_ccw_polygons_far_from_origin_and_rejects_cw_ones() {
    let small_ccw = vec![
        Vec2::new(1000.0, 1000.0),
        Vec2::new(1000.0 + 15.0 / 1024.0, 1000.0 - 6.0 / 1024.0),
        Vec2::new(1000.0 + 4.0 / 1024.0, 1000.0 + 4.0 / 1024.0),
    ];
    let mesh = build(&[(small_ccw.clone(), 0)]).expect("small CCW triangle far from origin is valid");
    assert_eq!(mesh.polygons().len(), 1);

    let mut small_cw = small_ccw;
    small_cw.reverse();
    assert_eq!(
        build(&[(small_cw, 0)]).err(),
        Some(BakeError2D::InvalidPolygon { index: 0 })
    );

    let quad_far = vec![
        Vec2::new(1000.0, 1000.0),
        Vec2::new(1000.0 + 2.0 / 1024.0, 1000.0),
        Vec2::new(1000.0 + 2.0 / 1024.0, 1000.0 + 2.0 / 1024.0),
        Vec2::new(1000.0, 1000.0 + 2.0 / 1024.0),
    ];
    let quad_mesh = build(&[(quad_far, 0)]).expect("small CCW quad far from origin is valid");
    assert_eq!(quad_mesh.polygons().len(), 1);

    let concave_far = vec![
        Vec2::new(1000.0, 1000.0),
        Vec2::new(1002.0, 1000.0),
        Vec2::new(1002.0, 1002.0),
        Vec2::new(1001.0, 1000.5),
        Vec2::new(1000.0, 1002.0),
    ];
    assert_eq!(
        build(&[(concave_far, 0)]).err(),
        Some(BakeError2D::InvalidPolygon { index: 0 })
    );

    let long_edge_collinear = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(5000.0, 0.0),
        Vec2::new(10000.0, 0.0),
        Vec2::new(10000.0, 10000.0),
    ];
    assert!(build(&[(long_edge_collinear, 0)]).is_ok());
}

#[test]
fn locates_points_through_the_grid() {
    let mesh = grid();

    assert_eq!(mesh.locate(Vec2::new(3.5, 7.5)), Some(73));
    assert_eq!(mesh.locate(Vec2::new(0.0, 0.0)), Some(0));
    assert_eq!(mesh.locate(Vec2::new(9.99, 9.99)), Some(99));
    // On a shared edge the lowest polygon wins.
    assert_eq!(mesh.locate(Vec2::new(3.0, 7.5)), Some(72));
    assert_eq!(mesh.locate(Vec2::new(11.0, 5.0)), None);
    assert_eq!(mesh.locate(Vec2::new(-0.5, -0.5)), None);
}

#[test]
fn closest_point_reaches_the_nearest_edge_within_the_distance() {
    let mesh = grid();

    assert_eq!(
        mesh.closest_point(Vec2::new(2.5, 2.5), 0.0),
        Some((22, Vec2::new(2.5, 2.5)))
    );
    assert_eq!(
        mesh.closest_point(Vec2::new(11.0, 5.5), 2.0),
        Some((59, Vec2::new(10.0, 5.5)))
    );
    assert_eq!(
        mesh.closest_point(Vec2::new(10.5, 10.5), 1.0),
        Some((99, Vec2::splat(10.0)))
    );
    assert_eq!(mesh.closest_point(Vec2::new(11.0, 5.5), 0.5), None);
}
