use super::*;

fn point(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn rectangle(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> PolygonWithHoles {
    PolygonWithHoles::simple(vec![
        point(min_x, min_y),
        point(max_x, min_y),
        point(max_x, max_y),
        point(min_x, max_y),
    ])
}

fn contour_area(contour: &[Vec2]) -> f32 {
    contour
        .iter()
        .zip(contour.iter().cycle().skip(1))
        .take(contour.len())
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum::<f32>()
        * 0.5
}

fn polygon_area(polygon: &PolygonWithHoles) -> f32 {
    contour_area(&polygon.outer).abs()
        - polygon
            .holes
            .iter()
            .map(|hole| contour_area(hole).abs())
            .sum::<f32>()
}

fn total_area(polygons: &[PolygonWithHoles]) -> f32 {
    polygons.iter().map(polygon_area).sum()
}

fn is_reflex(contour: &[Vec2]) -> bool {
    contour.iter().enumerate().any(|(index, point)| {
        let previous = contour[(index + contour.len() - 1) % contour.len()];
        let next = contour[(index + 1) % contour.len()];
        (point.x - previous.x) * (next.y - point.y) - (point.y - previous.y) * (next.x - point.x)
            < 0.0
    })
}

#[test]
fn union_keeps_a_concave_outline() {
    let polygons = union(&[rectangle(0.0, 0.0, 4.0, 1.0), rectangle(0.0, 0.0, 1.0, 4.0)]);

    assert_eq!(polygons.len(), 1);
    assert!(polygons[0].holes.is_empty());
    assert_eq!(polygon_area(&polygons[0]), 7.0);
    assert!(is_reflex(&polygons[0].outer));
}

#[test]
fn subtraction_preserves_a_clockwise_hole() {
    let polygons = subtract(
        &[rectangle(0.0, 0.0, 10.0, 10.0)],
        &[rectangle(3.0, 3.0, 7.0, 7.0)],
    );

    assert_eq!(polygons.len(), 1);
    assert_eq!(polygons[0].holes.len(), 1);
    assert!(contour_area(&polygons[0].outer) > 0.0);
    assert!(contour_area(&polygons[0].holes[0]) < 0.0);
    assert_eq!(polygon_area(&polygons[0]), 84.0);
}

#[test]
fn intersection_keeps_a_concave_region() {
    let subject = PolygonWithHoles::simple(vec![
        point(0.0, 0.0),
        point(4.0, 0.0),
        point(4.0, 1.0),
        point(1.0, 1.0),
        point(1.0, 4.0),
        point(0.0, 4.0),
    ]);
    let polygons = intersect(&[subject], &[rectangle(0.5, 0.5, 2.0, 2.0)]);

    assert_eq!(polygons.len(), 1);
    assert_eq!(polygon_area(&polygons[0]), 1.25);
    assert!(is_reflex(&polygons[0].outer));
}

#[test]
fn erosion_of_a_square_matches_the_hand_computed_inset() {
    let polygons = erode(&[rectangle(0.0, 0.0, 10.0, 10.0)], 1.0);

    assert_eq!(
        polygons,
        vec![PolygonWithHoles::simple(vec![
            point(1.0, 1.0),
            point(9.0, 1.0),
            point(9.0, 9.0),
            point(1.0, 9.0),
        ])]
    );
}

#[test]
fn stroking_a_polyline_adds_round_end_caps() {
    let polygons = stroke_polyline(&[point(0.0, 0.0), point(4.0, 0.0)], 1.0);

    assert_eq!(polygons.len(), 1);
    let min_x = polygons[0]
        .outer
        .iter()
        .map(|point| point.x)
        .min_by(f32::total_cmp);
    let max_x = polygons[0]
        .outer
        .iter()
        .map(|point| point.x)
        .max_by(f32::total_cmp);
    assert_eq!(min_x, Some(-1023.0 / 1024.0));
    assert_eq!(max_x, Some(5119.0 / 1024.0));
}

#[test]
fn convex_partition_obeys_the_vertex_cap_for_a_concave_shape() {
    let shape = union(&[rectangle(0.0, 0.0, 4.0, 1.0), rectangle(0.0, 0.0, 1.0, 4.0)]);
    let polygons = convex_partition(&shape, 3);

    assert!(polygons.len() > 1);
    assert!(polygons.iter().all(|polygon| polygon.len() <= 3));
    assert!(polygons.iter().all(|polygon| contour_area(polygon) > 0.0));
    assert_eq!(
        polygons
            .iter()
            .map(|polygon| contour_area(polygon))
            .sum::<f32>(),
        total_area(&shape)
    );
}

#[test]
fn convex_partition_preserves_holes() {
    let shape = PolygonWithHoles {
        outer: rectangle(0.0, 0.0, 10.0, 10.0).outer,
        holes: vec![vec![
            point(3.0, 3.0),
            point(3.0, 7.0),
            point(7.0, 7.0),
            point(7.0, 3.0),
        ]],
    };
    let polygons = convex_partition(&[shape], 3);

    assert!(polygons.iter().all(|polygon| polygon.len() <= 3));
    assert!(polygons.iter().all(|polygon| contour_area(polygon) > 0.0));
    assert_eq!(
        polygons
            .iter()
            .map(|polygon| contour_area(polygon))
            .sum::<f32>(),
        84.0
    );
}

#[test]
fn geometry_results_are_deterministic_across_runs() {
    let subject = [rectangle(0.0, 0.0, 10.0, 10.0)];
    let clip = [rectangle(2.0, 2.0, 8.0, 8.0)];
    let expected_difference = subtract(&subject, &clip);
    let expected_partition = convex_partition(&expected_difference, 4);

    for _ in 0..8 {
        assert_eq!(subtract(&subject, &clip), expected_difference);
        assert_eq!(
            convex_partition(&expected_difference, 4),
            expected_partition
        );
    }
}
