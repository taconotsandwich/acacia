use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::{FRAC_PI_2, PI};

use acacia_core::Vector2;
use acacia_curve::engine::CubicSegment;

use crate::engine::{MAX_SPLINE_POINTS, spline_segment_at, spline_tangent_mode_from_u8, spline2d_segment};
use crate::{Spline2D, SplineData, SplineError, SplinePoint2D, SplineTangentMode};

fn assert_near(actual: Vector2, expected: Vector2, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).length() <= tolerance,
        "{what}: {actual} != {expected}"
    );
}

fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!((actual - expected).abs() <= tolerance, "{what}: {actual} != {expected}");
}

fn point(x: f32, y: f32, mode: SplineTangentMode) -> SplinePoint2D {
    SplinePoint2D {
        position: Vector2::new(x, y),
        mode,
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
    Spline2D::default()
        .with_points(points)
        .expect("finite points")
        .with_closed(closed)
}

/// An L of two straight sides, 3 then 4 long.
fn corner() -> Spline2D {
    let linear = SplineTangentMode::Linear;
    spline(
        vec![
            point(0.0, 0.0, linear),
            point(3.0, 0.0, linear),
            point(3.0, 4.0, linear),
        ],
        false,
    )
}

/// The length of `spline` measured along a fine polyline.
fn polyline_length(spline: &Spline2D, samples: usize) -> f32 {
    let at = |index: usize| spline.position_at(index as f32 / samples as f32);
    (1..=samples).map(|index| at(index).distance(at(index - 1))).sum()
}

#[test]
fn linear_points_trace_straight_sides_at_an_even_pace() {
    let corner = corner();
    assert_eq!(corner.segment_count(), 2);
    assert_near(corner.position_at(0.0), Vector2::ZERO, 1e-6, "start");
    assert_near(
        corner.position_at(0.25),
        Vector2::new(1.5, 0.0),
        1e-6,
        "half the first side",
    );
    assert_near(corner.position_at(0.5), Vector2::new(3.0, 0.0), 1e-6, "the corner");
    assert_near(corner.position_at(0.625), Vector2::new(3.0, 1.0), 1e-6, "a quarter up");
    assert_near(corner.position_at(1.0), Vector2::new(3.0, 4.0), 1e-6, "end");
    assert_close(corner.length(), 7.0, 1e-5, "length");
}

#[test]
fn an_open_spline_clamps_and_a_closed_one_wraps() {
    let open = corner();
    assert_near(open.position_at(-0.5), Vector2::ZERO, 1e-6, "before");
    assert_near(open.position_at(1.5), Vector2::new(3.0, 4.0), 1e-6, "after");
    assert_near(open.position_at(f32::NAN), Vector2::ZERO, 1e-6, "not a number");
    assert_near(
        open.position_at_distance(-2.0),
        Vector2::ZERO,
        1e-6,
        "before by distance",
    );
    assert_near(
        open.position_at_distance(9.0),
        Vector2::new(3.0, 4.0),
        1e-6,
        "after by distance",
    );

    let closed = spline(open.points().to_vec(), true);
    assert_eq!(closed.segment_count(), 3);
    assert_close(closed.length(), 12.0, 1e-5, "closing side adds 5");
    assert_near(closed.position_at(1.0), Vector2::ZERO, 1e-6, "one wraps to the start");
    assert_near(
        closed.position_at(-1.0 / 3.0),
        Vector2::new(3.0, 4.0),
        1e-5,
        "negative wraps",
    );
    assert_near(
        closed.position_at(4.0 / 3.0),
        Vector2::new(3.0, 0.0),
        1e-5,
        "past one wraps",
    );
    assert_near(
        closed.position_at_distance(14.0),
        Vector2::new(2.0, 0.0),
        1e-5,
        "distance wraps",
    );
    assert_near(
        closed.position_at_distance(-1.0),
        Vector2::new(0.6, 0.8),
        1e-5,
        "negative distance wraps",
    );
}

#[test]
fn distance_walks_the_sides_by_their_length() {
    let corner = corner();
    assert_near(
        corner.position_at_distance(2.0),
        Vector2::new(2.0, 0.0),
        1e-5,
        "first side",
    );
    assert_near(
        corner.position_at_distance(5.0),
        Vector2::new(3.0, 2.0),
        1e-5,
        "second side",
    );
    assert_near(corner.tangent_at_distance(1.0), Vector2::UNIT_X, 1e-6, "along x");
    assert_near(corner.tangent_at_distance(6.0), Vector2::UNIT_Y, 1e-6, "along y");
    assert_close(corner.rotation_at_distance(1.0), 0.0, 1e-6, "facing x");
    assert_close(corner.rotation_at_distance(6.0), FRAC_PI_2, 1e-6, "facing y");
}

#[test]
fn tangents_and_rotation_follow_travel_even_where_a_handle_sits_on_its_point() {
    let linear = SplineTangentMode::Linear;
    let broken = SplineTangentMode::Broken;
    let bend = spline(
        vec![
            point(0.0, 0.0, linear),
            curved(
                Vector2::new(2.0, 0.0),
                Vector2::new(0.0, 1.0),
                Vector2::new(0.0, -1.0),
                broken,
            ),
        ],
        false,
    );
    // The linear start's handle sits on it, so the segment pauses there; the travel
    // direction is the one just inside the segment, toward the second handle.
    let start = bend.tangent_at(0.0);
    assert_close(start.length(), 1.0, 1e-5, "unit");
    assert!(start.x > 0.0 && start.y > 0.0, "leaves toward the in handle: {start}");
    assert_near(
        bend.tangent_at(1.0),
        Vector2::new(0.0, -1.0),
        1e-5,
        "arrives along its in tangent",
    );
    assert_close(bend.rotation_at(1.0), -FRAC_PI_2, 1e-5, "facing down");

    let reversed = spline(vec![point(2.0, 0.0, linear), point(0.0, 0.0, linear)], false);
    assert_close(reversed.rotation_at(0.5).abs(), PI, 1e-6, "facing -x");

    let still = spline(vec![point(1.0, 1.0, linear), point(1.0, 1.0, linear)], false);
    assert_eq!(still.tangent_at(0.5), Vector2::ZERO);
    assert_eq!(still.rotation_at(0.5), 0.0);
    assert_eq!(still.length(), 0.0);
    assert_near(
        still.position_at_distance(1.0),
        Vector2::ONE,
        1e-6,
        "a still spline holds its point",
    );
}

#[test]
fn auto_points_take_catmull_rom_tangents_and_open_ends_stand_in_for_their_neighbours() {
    let auto = SplineTangentMode::Auto;
    let points = [
        Vector2::ZERO,
        Vector2::new(1.0, 2.0),
        Vector2::new(4.0, 2.0),
        Vector2::new(7.0, -4.0),
    ];
    let open = spline(points.iter().map(|p| point(p.x, p.y, auto)).collect(), false);
    let middle = CubicSegment::catmull_rom(points[0], points[1], points[2], points[3]);
    let first = CubicSegment::catmull_rom(points[0], points[0], points[1], points[2]);
    for u in [0.0, 0.25, 0.5, 0.8] {
        assert_near(
            open.position_at((1.0 + u) / 3.0),
            middle.value(u),
            1e-5,
            "middle segment",
        );
        assert_near(open.position_at(u / 3.0), first.value(u), 1e-5, "first segment");
    }

    let closed = spline(open.points().to_vec(), true);
    let closing = CubicSegment::catmull_rom(points[2], points[3], points[0], points[1]);
    assert_near(closed.position_at(0.875), closing.value(0.5), 1e-5, "closing segment");
}

#[test]
fn continuous_and_broken_points_read_their_tangents_and_linear_ones_ignore_them() {
    let tangent = Vector2::new(0.0, 3.0);
    let segment = CubicSegment::new([
        Vector2::ZERO,
        tangent,
        Vector2::new(4.0, 0.0) + tangent,
        Vector2::new(4.0, 0.0),
    ]);
    for mode in [SplineTangentMode::Continuous, SplineTangentMode::Broken] {
        let arch = spline(
            vec![
                curved(Vector2::ZERO, -tangent, tangent, mode),
                curved(Vector2::new(4.0, 0.0), tangent, -tangent, mode),
            ],
            false,
        );
        assert_near(arch.position_at(0.5), segment.value(0.5), 1e-6, "arch top");
    }
    let ignored = spline(
        vec![
            curved(Vector2::ZERO, -tangent, tangent, SplineTangentMode::Linear),
            curved(Vector2::new(4.0, 0.0), tangent, -tangent, SplineTangentMode::Linear),
        ],
        false,
    );
    assert_near(ignored.position_at(0.5), Vector2::new(2.0, 0.0), 1e-6, "straight");
}

#[test]
fn a_continuous_point_passes_smoothly_whatever_its_tangents() {
    let middle = Vector2::new(4.0, 0.0);
    let corner = |mode| {
        vec![
            point(0.0, 0.0, SplineTangentMode::Linear),
            curved(middle, Vector2::new(-2.0, 0.0), Vector2::new(0.0, 1.0), mode),
            point(8.0, 4.0, SplineTangentMode::Linear),
        ]
    };
    let directions = |mode| {
        let path = spline(corner(mode), false);
        let arriving = spline2d_segment(&path, 0).expect("segment").points;
        let leaving = spline2d_segment(&path, 1).expect("segment").points;
        (arriving[3] - arriving[2], leaving[1] - leaving[0])
    };

    let (arriving, leaving) = directions(SplineTangentMode::Continuous);
    let halfway = Vector2::splat(core::f32::consts::FRAC_1_SQRT_2);
    assert_near(arriving, halfway * 2.0, 1e-6, "the arriving handle keeps its length");
    assert_near(leaving, halfway, 1e-6, "the leaving handle keeps its length");

    let (arriving, leaving) = directions(SplineTangentMode::Broken);
    assert_near(
        arriving,
        Vector2::new(2.0, 0.0),
        1e-6,
        "a broken point keeps its arriving handle",
    );
    assert_near(
        leaving,
        Vector2::new(0.0, 1.0),
        1e-6,
        "a broken point keeps its leaving handle",
    );
}

#[test]
fn a_continuous_point_reads_opposed_and_lone_tangents_as_they_are() {
    for (arriving, leaving) in [
        (Vector2::new(-3.0, -1.5), Vector2::new(1.0, 0.5)),
        (Vector2::ZERO, Vector2::new(0.3, 1.7)),
        (Vector2::new(0.3, 1.7), Vector2::ZERO),
    ] {
        let path = spline(
            vec![
                point(-8.0, 0.0, SplineTangentMode::Linear),
                curved(Vector2::ZERO, arriving, leaving, SplineTangentMode::Continuous),
                point(8.0, 0.0, SplineTangentMode::Linear),
            ],
            false,
        );
        assert_eq!(spline2d_segment(&path, 0).expect("segment").points[2], arriving);
        assert_eq!(spline2d_segment(&path, 1).expect("segment").points[1], leaving);
    }
}

#[test]
fn the_length_matches_a_fine_polyline_and_distance_inverts_it() {
    let continuous = SplineTangentMode::Continuous;
    let wave = spline(
        vec![
            curved(
                Vector2::ZERO,
                Vector2::new(-1.0, -2.0),
                Vector2::new(1.0, 2.0),
                continuous,
            ),
            curved(
                Vector2::new(3.0, 0.0),
                Vector2::new(-1.0, -1.0),
                Vector2::new(1.0, 1.0),
                continuous,
            ),
            curved(
                Vector2::new(6.0, 1.0),
                Vector2::new(-2.0, 0.5),
                Vector2::new(2.0, -0.5),
                continuous,
            ),
        ],
        false,
    );
    let length = wave.length();
    assert_close(length, polyline_length(&wave, 20_000), length * 1e-4, "length");
    for distance in [0.5, 2.0, length * 0.5, length - 0.25] {
        let target = wave.position_at_distance(distance);
        let nearest = wave.closest_point(target).expect("segments");
        let walked = polyline_length(&spline_prefix(&wave, nearest.fraction), 4_000);
        assert_close(walked, distance, length * 2e-4, "walked distance");
    }
}

/// The part of `spline` up to `fraction`, as a spline of its own.
fn spline_prefix(spline: &Spline2D, fraction: f32) -> Spline2D {
    let split = spline.split(fraction).expect("segments");
    let (segment, _) = spline_segment_at(spline.points().len(), spline.closed(), fraction).expect("segments");
    let points = split.points()[..segment + 2].to_vec();
    Spline2D::default().with_points(points).expect("finite")
}

#[test]
fn the_closest_point_lies_on_the_curve_at_its_fraction() {
    let corner = corner();
    let nearest = corner.closest_point(Vector2::new(1.0, 1.0)).expect("segments");
    assert_near(nearest.position, Vector2::new(1.0, 0.0), 1e-5, "foot on the first side");
    assert_close(nearest.distance, 1.0, 1e-5, "distance");
    assert_close(nearest.fraction, 1.0 / 6.0, 1e-5, "fraction");

    let continuous = SplineTangentMode::Continuous;
    let arch = spline(
        vec![
            curved(
                Vector2::ZERO,
                Vector2::new(0.0, -2.0),
                Vector2::new(0.0, 2.0),
                continuous,
            ),
            curved(
                Vector2::new(4.0, 0.0),
                Vector2::new(0.0, 2.0),
                Vector2::new(0.0, -2.0),
                continuous,
            ),
        ],
        true,
    );
    for query in [
        Vector2::new(2.0, 5.0),
        Vector2::new(-3.0, 0.5),
        Vector2::new(2.0, -0.3),
        Vector2::new(5.0, 1.0),
    ] {
        let nearest = arch.closest_point(query).expect("segments");
        assert_near(
            arch.position_at(nearest.fraction),
            nearest.position,
            1e-4,
            "on the curve",
        );
        assert_close(nearest.distance, nearest.position.distance(query), 1e-5, "distance");
        let best = (0..=4_000)
            .map(|index| arch.position_at(index as f32 / 4_000.0).distance(query))
            .fold(f32::INFINITY, f32::min);
        assert!(
            nearest.distance <= best + 1e-4,
            "{query}: {} > {best}",
            nearest.distance
        );
    }
    assert_eq!(Spline2D::default().closest_point(Vector2::ZERO), None);
}

#[test]
fn splitting_keeps_the_shape_and_inserts_after_the_segment_start() {
    let linear = SplineTangentMode::Linear;
    let corner = corner();
    let split = corner.split(0.25).expect("segments");
    assert_eq!(split.points().len(), 4);
    assert_eq!(split.points()[1], point(1.5, 0.0, linear));
    assert_close(split.length(), 7.0, 1e-5, "same length");

    let continuous = SplineTangentMode::Continuous;
    let auto = SplineTangentMode::Auto;
    let mixed = spline(
        vec![
            point(0.0, 0.0, auto),
            curved(
                Vector2::new(2.0, 2.0),
                Vector2::new(-1.0, 0.0),
                Vector2::new(1.0, 0.0),
                continuous,
            ),
            point(4.0, 0.0, auto),
            point(5.0, -2.0, linear),
        ],
        true,
    );
    for fraction in [0.1, 0.3, 0.6, 0.9] {
        let split = mixed.split(fraction).expect("segments");
        assert_eq!(split.points().len(), 5);
        assert_close(split.length(), mixed.length(), 1e-4, "same length");
        for index in 0..=200 {
            let query = mixed.position_at(index as f32 / 200.0);
            let nearest = split.closest_point(query).expect("segments");
            assert!(
                nearest.distance < 1e-3,
                "{fraction}: {query} left the curve by {}",
                nearest.distance
            );
        }
    }

    let closing = mixed.split(0.875).expect("segments");
    assert_eq!(closing.points()[..4].len(), 4);
    assert_eq!(closing.points()[4].mode, continuous);
    assert_near(
        closing.points()[4].position,
        mixed.position_at(0.875),
        1e-5,
        "appended on the closing side",
    );
    assert_eq!(closing.points()[0].mode, continuous, "the auto end keeps its tangents");
    assert_eq!(Spline2D::default().split(0.5), None);
}

#[test]
fn points_must_be_finite_and_few_enough() {
    let mut bad = point(0.0, 0.0, SplineTangentMode::Broken);
    bad.out_tangent.x = f32::INFINITY;
    assert_eq!(
        Spline2D::default().with_points(vec![bad]),
        Err(SplineError::NonFinitePoint)
    );
    bad.out_tangent.x = 0.0;
    bad.in_tangent.y = f32::NAN;
    assert_eq!(
        Spline2D::default().with_points(vec![bad]),
        Err(SplineError::NonFinitePoint)
    );
    bad.in_tangent.y = 0.0;
    bad.position.x = f32::NEG_INFINITY;
    assert_eq!(
        Spline2D::default().with_points(vec![bad]),
        Err(SplineError::NonFinitePoint)
    );
    let many = vec![SplinePoint2D::default(); MAX_SPLINE_POINTS + 1];
    assert_eq!(Spline2D::default().with_points(many), Err(SplineError::TooManyPoints));
    let full = spline(vec![SplinePoint2D::default(); MAX_SPLINE_POINTS], false);
    assert_eq!(full.split(0.5), None);
}

#[test]
fn a_spline_without_segments_holds_its_point() {
    let single = spline(vec![point(2.0, 3.0, SplineTangentMode::Auto)], true);
    assert_eq!(single.segment_count(), 0);
    assert_eq!(single.position_at(0.4), Vector2::new(2.0, 3.0));
    assert_eq!(single.position_at_distance(0.4), Vector2::new(2.0, 3.0));
    assert_eq!(single.tangent_at(0.4), Vector2::ZERO);
    assert_eq!(single.length(), 0.0);
    assert_eq!(Spline2D::default().position_at(0.5), Vector2::ZERO);
    assert!(!Spline2D::default().closed());
    assert!(single.closed());
}

#[test]
fn the_engine_locates_fractions_and_decodes_modes() {
    assert_eq!(spline_segment_at(1, false, 0.5), None);
    assert_eq!(spline_segment_at(3, false, 0.75), Some((1, 0.5)));
    assert_eq!(spline_segment_at(3, false, 1.0), Some((1, 1.0)));
    assert_eq!(spline_segment_at(3, true, 0.5), Some((1, 0.5)));
    assert_eq!(spline_segment_at(2, true, 0.75), Some((1, 0.5)));
    assert_eq!(spline_segment_at(3, true, 1.0), Some((0, 0.0)));
    for (raw, mode) in [
        (0, SplineTangentMode::Linear),
        (1, SplineTangentMode::Auto),
        (2, SplineTangentMode::Continuous),
        (3, SplineTangentMode::Broken),
    ] {
        assert_eq!(spline_tangent_mode_from_u8(raw), Some(mode));
        assert_eq!(mode as u8, raw);
    }
    assert_eq!(spline_tangent_mode_from_u8(4), None);
}

#[test]
fn the_engine_reads_each_segment_the_spline_samples() {
    let path = spline(
        vec![
            point(0.0, 0.0, SplineTangentMode::Linear),
            curved(
                Vector2::new(4.0, 0.0),
                Vector2::new(-1.0, 2.0),
                Vector2::new(1.0, -2.0),
                SplineTangentMode::Broken,
            ),
            point(4.0, 4.0, SplineTangentMode::Auto),
        ],
        true,
    );
    for segment in 0..3 {
        let curve = spline2d_segment(&path, segment).unwrap();
        for step in 0..=8 {
            let u = step as f32 / 8.0;
            let fraction = (segment as f32 + u) / 3.0;
            assert_near(curve.value(u), path.position_at(fraction), 1e-4, "segment sample");
        }
    }
    assert_eq!(spline2d_segment(&path, 3), None);
    assert_eq!(spline2d_segment(&Spline2D::default(), 0), None);
}

#[test]
fn points_serialize_by_field_and_mode_name() {
    let point = curved(
        Vector2::new(1.0, 2.0),
        Vector2::new(-0.5, 0.0),
        Vector2::new(0.5, 0.25),
        SplineTangentMode::Continuous,
    );
    let json = serde_json::to_value(point).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "position": [1.0, 2.0],
            "in_tangent": [-0.5, 0.0],
            "out_tangent": [0.5, 0.25],
            "mode": "Continuous",
        })
    );
    assert_eq!(serde_json::from_value::<SplinePoint2D>(json).unwrap(), point);
    assert!(serde_json::from_value::<SplineTangentMode>(serde_json::json!("Sharp")).is_err());
}

#[test]
fn spline_data_keeps_one_value_per_point() {
    let heights = SplineData::new(vec![1.0_f32, 0.5, 2.0]);
    assert_eq!(heights.len(), 3);
    assert!(!heights.is_empty());
    assert_eq!(heights.get(1), Some(&0.5));
    assert_eq!(heights.get(3), None);
    assert_eq!(heights.values(), &[1.0, 0.5, 2.0]);
    assert!(SplineData::<bool>::default().is_empty());
}
