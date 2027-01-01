use super::*;
use acacia_core::{Geometry2D, Vector2};
use acacia_spline::SplineData;

use crate::{ShapePointStyle, Terrain2D, Terrain2DError};

const EPSILON: f32 = 1e-4;

fn linear_point(position: [f32; 2]) -> SplinePoint2D {
    SplinePoint2D {
        position: Vector2::from(position),
        ..SplinePoint2D::default()
    }
}

fn curved(position: Vector2, in_tangent: Vector2, out_tangent: Vector2, mode: SplineTangentMode) -> SplinePoint2D {
    SplinePoint2D {
        position,
        in_tangent,
        out_tangent,
        mode,
    }
}

fn spline(points: Vec<SplinePoint2D>, closed: bool) -> Spline2D {
    Spline2D::default().with_points(points).unwrap().with_closed(closed)
}

fn linear(points: &[[f32; 2]], closed: bool) -> Spline2D {
    spline(points.iter().copied().map(linear_point).collect(), closed)
}

fn assert_close(actual: Vector2, expected: Vector2) {
    assert!(actual.distance(expected) < EPSILON, "expected {expected}, got {actual}");
}

fn assert_outline(actual: &[Vector2], expected: &[Vector2]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (&a, &e) in actual.iter().zip(expected) {
        assert_close(a, e);
    }
}

/// A closed blob whose curved points turn clockwise.
fn clockwise_blob() -> Spline2D {
    spline(
        vec![
            curved(
                Vector2::new(0.0, 0.0),
                Vector2::new(0.5, -1.0),
                Vector2::new(-0.5, 1.0),
                SplineTangentMode::Broken,
            ),
            linear_point([0.0, 4.0]),
            curved(
                Vector2::new(4.0, 4.0),
                Vector2::new(-1.0, 0.5),
                Vector2::new(1.0, -0.5),
                SplineTangentMode::Continuous,
            ),
            linear_point([4.0, 0.0]),
        ],
        true,
    )
}

#[test]
fn linear_points_flatten_to_their_polygon() {
    let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let mut outline = Vec::new();

    compute(&linear(&square, true), 16, &mut outline);
    assert_eq!(outline, square.map(Vector2::from).to_vec());

    let ground = [[0.0, 0.0], [2.0, 1.0], [5.0, 1.0]];
    compute(&linear(&ground, false), 16, &mut outline);
    assert_eq!(outline, ground.map(Vector2::from).to_vec());

    // Fewer than three points draw nothing when closed, though a spline traces a
    // closed pair as two segments; fewer than two draw nothing when open.
    let pair = linear(&square[..2], true);
    assert_eq!(pair.segment_count(), 2);
    assert_eq!(drawn_segment_count(&pair), 0);
    compute(&pair, 16, &mut outline);
    assert!(outline.is_empty());
    compute(&linear(&square[..1], false), 16, &mut outline);
    assert!(outline.is_empty());
    assert_eq!(drawn_segment_count(&linear(&square[..2], false)), 1);
    assert_eq!(drawn_segment_count(&linear(&square[..3], true)), 3);
}

#[test]
fn curved_segment_yields_detail_samples_of_the_spline() {
    let path = spline(
        vec![
            curved(
                Vector2::new(0.0, 0.0),
                Vector2::ZERO,
                Vector2::new(1.0, 2.0),
                SplineTangentMode::Continuous,
            ),
            linear_point([4.0, 0.0]),
            linear_point([6.0, 0.0]),
        ],
        false,
    );
    let mut outline = Vec::new();

    compute(&path, 8, &mut outline);
    // The start point, eight samples on the curved segment (ending on the second
    // point), then the straight segment's end point only.
    assert_eq!(outline.len(), 1 + 8 + 1);
    assert_close(outline[0], Vector2::ZERO);
    for (step, actual) in outline.iter().enumerate().take(9).skip(1) {
        assert_close(*actual, path.position_at(step as f32 / 16.0));
    }
    assert_close(outline[8], Vector2::new(4.0, 0.0));
    assert_close(outline[9], Vector2::new(6.0, 0.0));
    // The curve leaves the chord: the tangent pulls it upward.
    assert!(outline[4].y > 0.5, "{outline:?}");

    // Detail is clamped to 1..=64.
    compute(&path, 0, &mut outline);
    assert_eq!(outline.len(), 1 + 1 + 1);
    compute(&path, 1000, &mut outline);
    assert_eq!(outline.len(), 1 + 64 + 1);
}

#[test]
fn auto_points_flatten_as_curves_and_close_without_repeating_the_start() {
    let path = spline(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|position| SplinePoint2D {
                mode: SplineTangentMode::Auto,
                ..linear_point(position)
            })
            .collect(),
        true,
    );
    let mut outline = Vec::new();
    compute(&path, 4, &mut outline);
    // Four curved segments of four samples each, less the repeated first point.
    assert_eq!(outline.len(), 1 + 4 * 4 - 1);
    for (index, sample) in outline.iter().enumerate() {
        assert_close(*sample, path.position_at(index as f32 / 16.0));
    }
    assert!(!is_straight(&path, 0));
    assert!(is_straight(&linear(&[[0.0, 0.0], [1.0, 0.0]], false), 0));
}

#[test]
fn clockwise_outline_is_made_counterclockwise() {
    let clockwise_square = linear(&[[0.0, 0.0], [0.0, 4.0], [4.0, 4.0], [4.0, 0.0]], true);
    let mut outline = Vec::new();

    compute(&clockwise_square, 16, &mut outline);
    assert!(!Geometry2D::is_polygon_clockwise(&outline));
    let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    assert_eq!(outline, square.map(Vector2::from).to_vec());

    // A curved clockwise shape traces the same samples the other way round, still
    // starting at the first point.
    let blob = clockwise_blob();
    let mut raw = Vec::new();
    flatten(&blob, 8, &mut raw);
    assert!(Geometry2D::is_polygon_clockwise(&raw));
    compute(&blob, 8, &mut outline);
    assert!(!Geometry2D::is_polygon_clockwise(&outline));
    let mut expected = vec![raw[0]];
    expected.extend(raw[1..].iter().rev());
    assert_outline(&outline, &expected);

    let reversed = counterclockwise(&blob, 8).unwrap();
    assert!(reversed.closed());
    let order: Vec<usize> = reversed_order(4).collect();
    assert_eq!(order, [0, 3, 2, 1]);
    for (point, &authored) in reversed.points().iter().zip(&order) {
        let source = blob.points()[authored];
        assert_eq!(point.position, source.position);
        assert_eq!(point.in_tangent, source.out_tangent);
        assert_eq!(point.out_tangent, source.in_tangent);
    }
    assert_eq!(reversed_order(0).count(), 0);
    assert_eq!(counterclockwise(&linear(&square, true), 8), None);

    // Open shapes keep their direction.
    let open = linear(&[[0.0, 0.0], [0.0, 4.0], [4.0, 4.0], [4.0, 0.0]], false);
    assert_eq!(counterclockwise(&open, 16), None);
    compute(&open, 16, &mut outline);
    assert_eq!(outline[1], Vector2::new(0.0, 4.0));
}

#[test]
fn a_terrain_outlines_its_spline_at_its_detail() {
    let blob = clockwise_blob();
    let mut terrain = Terrain2D::default().with_spline_detail(4).unwrap();
    terrain
        .set_spline(blob.clone(), SplineData::new(vec![ShapePointStyle::default(); 4]))
        .unwrap();
    let mut from_terrain = vec![Vector2::ZERO; 3];
    assert_eq!(terrain.get_outline(&mut from_terrain), from_terrain.len());
    let mut from_spline = vec![Vector2::ZERO; 3];
    assert_eq!(
        Terrain2D::compute_outline(&blob, 4, &mut from_spline),
        from_spline.len()
    );
    assert_eq!(from_terrain, from_spline);
    compute(&blob, 4, &mut from_spline);
    assert_eq!(from_terrain, from_spline);
}

#[test]
fn a_split_point_takes_the_blended_style_of_its_segment() {
    let path = linear(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]], true);
    let styles = SplineData::new(vec![
        ShapePointStyle {
            height: 1.0,
            sprite_variant: 2,
            corner: false,
        },
        ShapePointStyle {
            height: 3.0,
            sprite_variant: 5,
            corner: false,
        },
        ShapePointStyle {
            height: 0.5,
            sprite_variant: 7,
            corner: false,
        },
    ]);

    // A quarter of the way along the first of three segments.
    let (index, style) = Terrain2D::split_style(&path, &styles, 0.25 / 3.0).unwrap().unwrap();
    assert_eq!(index, 1);
    assert!((style.height - 1.5).abs() < EPSILON, "{style:?}");
    assert_eq!(style.sprite_variant, 2);
    assert!(style.corner);
    let split = path.split(0.25 / 3.0).unwrap();
    assert_close(split.points()[index].position, Vector2::new(1.0, 0.0));

    // The closing segment inserts after the last point and blends toward the first.
    let (index, style) = Terrain2D::split_style(&path, &styles, 2.5 / 3.0).unwrap().unwrap();
    assert_eq!(index, 3);
    assert!((style.height - 0.75).abs() < EPSILON, "{style:?}");
    assert_eq!(style.sprite_variant, 7);

    let lone = linear(&[[0.0, 0.0]], false);
    let one = SplineData::new(vec![ShapePointStyle::default()]);
    assert_eq!(Terrain2D::split_style(&lone, &one, 0.5), Ok(None));
}

#[test]
fn a_split_refuses_styles_and_fractions_it_cannot_blend() {
    let path = linear(&[[0.0, 0.0], [4.0, 0.0]], false);
    let styles = SplineData::new(vec![ShapePointStyle::default(); 2]);
    assert_eq!(
        Terrain2D::split_style(&path, &SplineData::default(), 0.5),
        Err(Terrain2DError::PointStyleCount)
    );
    assert_eq!(
        Terrain2D::split_style(&path, &styles, f32::NAN),
        Err(Terrain2DError::NonFinite)
    );
    let negative = SplineData::new(vec![ShapePointStyle::default().with_height(-1.0); 2]);
    assert_eq!(
        Terrain2D::split_style(&path, &negative, 0.5),
        Err(Terrain2DError::PointHeight)
    );
}
