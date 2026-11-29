use super::*;
use lyon_tessellation::path::math::point;

fn square(left: f32, top: f32, right: f32, bottom: f32) -> Vec<Point> {
    vec![
        point(left, top),
        point(right, top),
        point(right, bottom),
        point(left, bottom),
    ]
}

/// The box `[left, top, right, bottom]` the solid inside of a fill spans.
fn inside_bounds(vertices: &[UiPathVertex]) -> [f32; 4] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for vertex in vertices.iter().filter(|vertex| vertex.radius > 0.0) {
        let [x, y] = vertex.position;
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x),
            bounds[3].max(y),
        ];
    }
    bounds
}

#[test]
fn a_contour_inside_the_box_is_kept_whole() {
    let contour = square(2.0, 2.0, 8.0, 8.0);
    assert_eq!(
        clip_contour(contour.clone(), [0.0, 0.0, 10.0, 10.0]),
        Some(contour)
    );
}

#[test]
fn a_contour_across_the_box_is_cut_at_its_sides() {
    let clipped = clip_contour(square(-5.0, 4.0, 15.0, 20.0), [0.0, 0.0, 10.0, 10.0]).unwrap();
    for corner in square(0.0, 4.0, 10.0, 10.0) {
        assert!(clipped.contains(&corner), "{corner:?} in {clipped:?}");
    }
    assert!(
        clipped
            .iter()
            .all(|p| (0.0..=10.0).contains(&p.x) && (4.0..=10.0).contains(&p.y))
    );
}

#[test]
fn a_contour_outside_the_box_is_dropped() {
    assert_eq!(
        clip_contour(square(12.0, 0.0, 20.0, 10.0), [0.0, 0.0, 10.0, 10.0]),
        None
    );
}

#[test]
fn a_shape_is_filled_where_its_placement_puts_it_and_cut_to_the_box() {
    let placement = Transform::scale(2.0, 3.0).then_translate(vector(10.0, 20.0));
    let color = [0.0, 0.0, 1.0, 1.0];
    let whole = fill_placed(
        "M 1 1 L 4 1 L 4 2 L 1 2 Z",
        FillRule::NonZero,
        &placement,
        [0.0, 0.0, 100.0, 100.0],
        color,
    )
    .unwrap();
    assert_eq!(inside_bounds(&whole), [12.0, 23.0, 18.0, 26.0]);
    assert!(whole.iter().all(|vertex| vertex.color == color));

    let cut = fill_placed(
        "M 1 1 L 4 1 L 4 2 L 1 2 Z",
        FillRule::NonZero,
        &placement,
        [0.0, 0.0, 15.0, 100.0],
        color,
    )
    .unwrap();
    assert_eq!(inside_bounds(&cut), [12.0, 23.0, 15.0, 26.0]);
}

#[test]
fn an_even_odd_hole_survives_the_cut() {
    let ring = "M 0 0 L 10 0 L 10 10 L 0 10 Z M 3 3 L 7 3 L 7 7 L 3 7 Z";
    let filled = fill_placed(
        ring,
        FillRule::EvenOdd,
        &Transform::identity(),
        [0.0, 0.0, 5.0, 10.0],
        [1.0; 4],
    )
    .unwrap();
    let solid: Vec<_> = filled.iter().filter(|vertex| vertex.radius > 0.0).collect();
    assert!(!solid.is_empty());
    assert!(solid.iter().all(|vertex| vertex.position[0] <= 5.0));
    // No solid triangle reaches into the hole's cut half.
    let covers_hole = solid.as_chunks::<3>().0.iter().any(|triangle| {
        let centroid = triangle.iter().fold([0.0f32; 2], |sum, vertex| {
            [
                sum[0] + vertex.position[0] / 3.0,
                sum[1] + vertex.position[1] / 3.0,
            ]
        });
        (3.0..5.0).contains(&centroid[0]) && (3.0..7.0).contains(&centroid[1])
    });
    assert!(!covers_hole);
}
