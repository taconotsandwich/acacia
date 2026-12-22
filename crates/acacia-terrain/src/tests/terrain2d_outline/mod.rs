use super::*;
use crate::terrain2d::{ShapePoint, ShapeTangentMode};
use acacia_core::Geometry2D;
use glam::Vec2;

const EPSILON: f32 = 1e-4;

fn linear(points: &[[f32; 2]]) -> Vec<ShapePoint> {
    points.iter().map(|&p| ShapePoint::linear(Vec2::from(p))).collect()
}

fn assert_close(actual: Vec2, expected: Vec2) {
    assert!(actual.distance(expected) < EPSILON, "expected {expected}, got {actual}");
}

fn assert_outline(actual: &[Vec2], expected: &[Vec2]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (&a, &e) in actual.iter().zip(expected) {
        assert_close(a, e);
    }
}

/// A closed blob whose curved points turn clockwise.
fn clockwise_blob() -> Vec<ShapePoint> {
    vec![
        ShapePoint::curved(
            Vec2::new(0.0, 0.0),
            Vec2::new(0.5, -1.0),
            Vec2::new(-0.5, 1.0),
            ShapeTangentMode::Broken,
        ),
        ShapePoint::linear(Vec2::new(0.0, 4.0)),
        ShapePoint::curved(
            Vec2::new(4.0, 4.0),
            Vec2::new(-1.0, 0.5),
            Vec2::new(1.0, -0.5),
            ShapeTangentMode::Continuous,
        ),
        ShapePoint::linear(Vec2::new(4.0, 0.0)),
    ]
}

#[test]
fn linear_points_flatten_to_their_polygon() {
    let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let mut outline = Vec::new();

    compute(&linear(&square), false, 16, &mut outline);
    assert_eq!(outline, square.map(Vec2::from).to_vec());

    let ground = [[0.0, 0.0], [2.0, 1.0], [5.0, 1.0]];
    compute(&linear(&ground), true, 16, &mut outline);
    assert_eq!(outline, ground.map(Vec2::from).to_vec());

    // Fewer than three points draw nothing when closed, fewer than two
    // when open.
    compute(&linear(&square[..2]), false, 16, &mut outline);
    assert!(outline.is_empty());
    compute(&linear(&square[..1]), true, 16, &mut outline);
    assert!(outline.is_empty());
}

#[test]
fn curved_segment_yields_detail_samples() {
    let points = [
        ShapePoint::curved(
            Vec2::new(0.0, 0.0),
            Vec2::ZERO,
            Vec2::new(1.0, 2.0),
            ShapeTangentMode::Continuous,
        ),
        ShapePoint::linear(Vec2::new(4.0, 0.0)),
        ShapePoint::linear(Vec2::new(6.0, 0.0)),
    ];
    let mut outline = Vec::new();

    compute(&points, true, 8, &mut outline);
    // The start point, eight samples on the curved segment (ending on the
    // second point), then the straight segment's end point only.
    assert_eq!(outline.len(), 1 + 8 + 1);
    assert_close(outline[0], points[0].position);
    for (step, actual) in outline.iter().enumerate().take(9).skip(1) {
        let expected = evaluate(&points, true, 0, step as f32 / 8.0).unwrap();
        assert_close(*actual, expected);
    }
    assert_close(outline[8], points[1].position);
    assert_close(outline[9], points[2].position);
    // The curve leaves the chord: the tangent pulls it upward.
    assert!(outline[4].y > 0.5, "{outline:?}");

    // Detail is clamped to 1..=64.
    compute(&points, true, 0, &mut outline);
    assert_eq!(outline.len(), 1 + 1 + 1);
    compute(&points, true, 1000, &mut outline);
    assert_eq!(outline.len(), 1 + 64 + 1);

    assert_eq!(evaluate(&points, true, 2, 0.5), None);
}

#[test]
fn split_keeps_the_curve_unchanged() {
    let start = ShapePoint {
        height: 1.0,
        sprite_variant: 2,
        ..ShapePoint::curved(
            Vec2::new(0.0, 0.0),
            Vec2::new(-1.0, 0.0),
            Vec2::new(1.0, 3.0),
            ShapeTangentMode::Broken,
        )
    };
    let end = ShapePoint {
        height: 3.0,
        ..ShapePoint::curved(
            Vec2::new(5.0, 1.0),
            Vec2::new(-2.0, 2.0),
            Vec2::new(2.0, -2.0),
            ShapeTangentMode::Continuous,
        )
    };
    let t = 0.3;

    let (new_start, inserted, new_end) = split(start, end, t);

    let original = [start, end];
    let halves = [new_start, inserted, new_end];
    for step in 0..=20 {
        let s = step as f32 / 20.0;
        let before = evaluate(&halves, true, 0, s).unwrap();
        assert_close(before, evaluate(&original, true, 0, t * s).unwrap());
        let after = evaluate(&halves, true, 1, s).unwrap();
        assert_close(after, evaluate(&original, true, 0, t + (1.0 - t) * s).unwrap());
    }
    assert_eq!(inserted.mode, ShapeTangentMode::Continuous);
    assert!((inserted.height - 1.6).abs() < EPSILON);
    assert_eq!(inserted.sprite_variant, 2);
    // Only the tangents facing the split change.
    assert_eq!(new_start.left_tangent, start.left_tangent);
    assert_eq!(new_end.right_tangent, end.right_tangent);

    // A straight side gains a linear point on its chord.
    let (straight_start, on_chord, straight_end) = split(
        ShapePoint::linear(Vec2::ZERO),
        ShapePoint::linear(Vec2::new(10.0, 0.0)),
        0.25,
    );
    assert_eq!(on_chord.mode, ShapeTangentMode::Linear);
    assert_close(on_chord.position, Vec2::new(2.5, 0.0));
    let halves = [straight_start, on_chord, straight_end];
    for step in 0..=20 {
        let t = step as f32 / 20.0;
        let (segment, parameter) = if t <= 0.25 {
            (0, t / 0.25)
        } else {
            (1, (t - 0.25) / 0.75)
        };
        assert_close(
            evaluate(&halves, true, segment, parameter).unwrap(),
            Vec2::new(10.0 * t, 0.0),
        );
    }
}

#[test]
fn find_nearest_returns_segment_and_parameter() {
    let square = linear(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]);

    let right_side = find_nearest(&square, false, 16, Vec2::new(4.5, 1.0)).unwrap();
    assert_eq!(right_side.segment, 1);
    assert!((right_side.t - 0.25).abs() < EPSILON, "{right_side:?}");
    assert!((right_side.distance - 0.5).abs() < EPSILON, "{right_side:?}");
    assert_close(
        evaluate(&square, false, right_side.segment, right_side.t).unwrap(),
        Vec2::new(4.0, 1.0),
    );

    // The closing segment of a closed shape is found too.
    let left_side = find_nearest(&square, false, 16, Vec2::new(-1.0, 1.0)).unwrap();
    assert_eq!(left_side.segment, 3);
    assert!((left_side.t - 0.75).abs() < EPSILON, "{left_side:?}");

    // An open shape has no closing segment.
    let open = find_nearest(&square, true, 16, Vec2::new(-1.0, 1.0)).unwrap();
    assert_eq!(open.segment, 0);

    // On a curve, the parameter places the nearest point on the curve.
    let curve = [
        ShapePoint::curved(
            Vec2::ZERO,
            Vec2::ZERO,
            Vec2::new(0.0, 2.0),
            ShapeTangentMode::Continuous,
        ),
        ShapePoint::curved(
            Vec2::new(4.0, 0.0),
            Vec2::new(0.0, 2.0),
            Vec2::ZERO,
            ShapeTangentMode::Continuous,
        ),
    ];
    let top = find_nearest(&curve, true, 64, Vec2::new(2.0, 3.0)).unwrap();
    assert_eq!(top.segment, 0);
    assert!((top.t - 0.5).abs() < 0.02, "{top:?}");
    let on_curve = evaluate(&curve, true, 0, top.t).unwrap();
    assert!((on_curve.distance(Vec2::new(2.0, 3.0)) - top.distance).abs() < 0.01);

    assert_eq!(find_nearest(&square[..1], true, 16, Vec2::ZERO), None);
}

#[test]
fn clockwise_outline_is_made_counterclockwise() {
    let clockwise_square = linear(&[[0.0, 0.0], [0.0, 4.0], [4.0, 4.0], [4.0, 0.0]]);
    let mut outline = Vec::new();

    compute(&clockwise_square, false, 16, &mut outline);
    assert!(!Geometry2D::is_polygon_clockwise(&outline));
    let counterclockwise = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]].map(Vec2::from);
    assert_eq!(outline, counterclockwise.to_vec());
    assert!(Geometry2D::is_polygon_clockwise(&[
        counterclockwise[0],
        counterclockwise[3],
        counterclockwise[2],
        counterclockwise[1],
    ]));

    // A curved clockwise shape traces the same samples the other way round,
    // still starting at the first point.
    let blob = clockwise_blob();
    let mut raw = Vec::new();
    flatten(&blob, false, 8, &mut raw);
    assert!(Geometry2D::is_polygon_clockwise(&raw));
    compute(&blob, false, 8, &mut outline);
    assert!(!Geometry2D::is_polygon_clockwise(&outline));
    let mut expected = vec![raw[0]];
    expected.extend(raw[1..].iter().rev());
    assert_outline(&outline, &expected);

    // Open shapes keep their direction.
    compute(&clockwise_square, true, 16, &mut outline);
    assert_eq!(outline[1], Vec2::new(0.0, 4.0));
}
