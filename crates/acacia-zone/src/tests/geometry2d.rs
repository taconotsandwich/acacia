use acacia_core::Vector2;
use glam::Vec2;

use crate::{Zone2D, ZoneBounds2D, ZoneErrorCode, ZoneGeometry2D, ZoneShape2D};

fn assert_approx(actual: f32, expected: f32, eps: f32) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} +/- {eps}, got {actual}"
    );
}

fn assert_vec2_approx(actual: Vec2, expected: Vec2, eps: f32) {
    assert!(
        actual.distance(expected) <= eps,
        "expected {expected:?} +/- {eps}, got {actual:?}"
    );
}

#[test]
fn global_ignores_placement_and_projects_inside_everywhere() {
    let geom = ZoneGeometry2D::prepare(
        &ZoneShape2D::Global,
        Vec2::new(f32::NAN, f32::INFINITY),
        f32::NAN,
        Vec2::ZERO,
    )
    .unwrap();
    assert_eq!(geom.bounds(), None);

    let p = Vec2::new(-123.5, 45.25);
    let proj = geom.project(p);
    assert!(proj.inside);
    assert_eq!(proj.point, p);
    assert_eq!(proj.distance, 0.0);
}

#[test]
fn rect_and_circle_project_boundaries_and_bounds() {
    let rect = ZoneGeometry2D::prepare(
        &ZoneShape2D::Rect {
            size: Vector2::new(4.0, 2.0),
        },
        Vec2::new(10.0, 5.0),
        std::f32::consts::FRAC_PI_2,
        Vec2::new(-1.0, 2.0),
    )
    .unwrap();
    // Scaled half-extents: (2, 2), rotated 90 deg -> world extents (4, 4) around (10, 5).
    assert_eq!(
        rect.bounds(),
        Some(ZoneBounds2D::new(Vec2::new(8.0, 3.0), Vec2::new(12.0, 7.0)))
    );
    let inside = rect.project(Vec2::new(11.0, 6.0));
    assert!(inside.inside);
    assert_eq!(inside.distance, 0.0);
    assert_eq!(inside.point, Vec2::new(11.0, 6.0));

    let outside = rect.project(Vec2::new(15.0, 7.0));
    assert!(!outside.inside);
    assert_vec2_approx(outside.point, Vec2::new(12.0, 7.0), 1e-4);
    assert_approx(outside.distance, 3.0, 1e-4);

    // Circle stays round under nonuniform scale: max(|1.0|, |-3.0|) = 3.0.
    let circle = ZoneGeometry2D::prepare(
        &ZoneShape2D::Circle { radius: 2.0 },
        Vec2::new(1.0, -2.0),
        0.75,
        Vec2::new(1.0, -3.0),
    )
    .unwrap();
    let proj = circle.project(Vec2::new(11.0, -2.0));
    assert!(!proj.inside);
    assert_vec2_approx(proj.point, Vec2::new(7.0, -2.0), 1e-4);
    assert_approx(proj.distance, 4.0, 1e-4);
}

#[test]
fn capsule_projects_round_caps_and_zero_half_height_ball() {
    let cap = ZoneGeometry2D::prepare(
        &ZoneShape2D::Capsule {
            radius: 1.0,
            half_height: 2.0,
        },
        Vec2::ZERO,
        0.0,
        Vec2::new(2.0, 1.5),
    )
    .unwrap();
    // Scaled radius = 1 * 2 = 2, scaled half_height = 2 * 1.5 = 3, total height = 10 (-5..+5).
    let bounds = cap.bounds().unwrap();
    assert_vec2_approx(bounds.min, Vec2::new(-2.0, -5.0), 1e-4);
    assert_vec2_approx(bounds.max, Vec2::new(2.0, 5.0), 1e-4);

    let in_cap = cap.project(Vec2::new(0.0, 4.5));
    assert!(in_cap.inside);
    assert_eq!(in_cap.distance, 0.0);

    let out_side = cap.project(Vec2::new(5.0, 1.0));
    assert!(!out_side.inside);
    assert_vec2_approx(out_side.point, Vec2::new(2.0, 1.0), 1e-4);
    assert_approx(out_side.distance, 3.0, 1e-4);

    let out_top = cap.project(Vec2::new(0.0, 7.0));
    assert!(!out_top.inside);
    assert_vec2_approx(out_top.point, Vec2::new(0.0, 5.0), 1e-4);
    assert_approx(out_top.distance, 2.0, 1e-4);

    let ball_cap = ZoneGeometry2D::prepare(
        &ZoneShape2D::Capsule {
            radius: 2.0,
            half_height: 0.0,
        },
        Vec2::ZERO,
        0.0,
        Vec2::new(1.5, 4.0),
    )
    .unwrap();
    let ball_proj = ball_cap.project(Vec2::new(0.0, 5.0));
    assert!(!ball_proj.inside);
    assert_vec2_approx(ball_proj.point, Vec2::new(0.0, 3.0), 1e-4);
    assert_approx(ball_proj.distance, 2.0, 1e-4);
}

#[test]
fn concave_polygon_projects_notch_edges_corners_and_reflection() {
    // Clockwise L-shape: reflection scale (-1, 1) flips it horizontally cleanly.
    let l_shape = ZoneShape2D::Polygon {
        points: vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(0.0, 2.0),
            Vector2::new(1.0, 2.0),
            Vector2::new(1.0, 1.0),
            Vector2::new(2.0, 1.0),
            Vector2::new(2.0, 0.0),
        ],
    };
    let unmirrored = ZoneGeometry2D::prepare(&l_shape, Vec2::ZERO, 0.0, Vec2::ONE).unwrap();
    // Inside lower wing and near reflex corner.
    assert!(unmirrored.project(Vec2::new(0.5, 0.5)).inside);
    assert!(unmirrored.project(Vec2::new(0.95, 0.95)).inside);
    assert!(unmirrored.project(Vec2::new(1.5, 0.5)).inside);
    // Inside boundary reflex vertex (1, 1) and inside notch cavity.
    assert!(unmirrored.project(Vec2::new(1.0, 1.0)).inside);
    let in_notch = unmirrored.project(Vec2::new(1.5, 1.5));
    assert!(!in_notch.inside);
    assert_approx(in_notch.distance, 0.5, 1e-4);
    // Notch query closest to the vertical notch wall edge, plus outer corner projection.
    let notch_edge = unmirrored.project(Vec2::new(1.4, 1.4));
    assert!(!notch_edge.inside);
    assert_vec2_approx(notch_edge.point, Vec2::new(1.0, 1.4), 1e-4);
    let outer_corner = unmirrored.project(Vec2::new(2.3, 1.4));
    assert!(!outer_corner.inside);
    assert_vec2_approx(outer_corner.point, Vec2::new(2.0, 1.0), 1e-4);
    assert_approx(outer_corner.distance, 0.5, 1e-4);

    // Mirrored on X -> occupies x in [-2, 0].
    let mirrored = ZoneGeometry2D::prepare(&l_shape, Vec2::ZERO, 0.0, Vec2::new(-1.0, 1.0)).unwrap();
    assert!(mirrored.project(Vec2::new(-1.5, 0.5)).inside);
    assert!(!mirrored.project(Vec2::new(-1.5, 1.5)).inside);
    assert!(!mirrored.project(Vec2::new(0.5, 0.5)).inside);
}

#[test]
fn invalid_2d_shapes_and_transforms_are_rejected() {
    let invalid_shapes = [
        ZoneShape2D::Rect {
            size: Vector2::new(0.0, 1.0),
        },
        ZoneShape2D::Rect {
            size: Vector2::new(1.0, -1.0),
        },
        ZoneShape2D::Circle { radius: 0.0 },
        ZoneShape2D::Circle { radius: f32::NAN },
        ZoneShape2D::Capsule {
            radius: 0.0,
            half_height: 1.0,
        },
        ZoneShape2D::Capsule {
            radius: 1.0,
            half_height: -0.1,
        },
        // Too few vertices
        ZoneShape2D::Polygon {
            points: vec![Vector2::ZERO, Vector2::UNIT_X],
        },
        // Collinear triangle
        ZoneShape2D::Polygon {
            points: vec![Vector2::ZERO, Vector2::new(1.0, 0.0), Vector2::new(2.0, 0.0)],
        },
        // Self-intersecting bowtie
        ZoneShape2D::Polygon {
            points: vec![
                Vector2::new(0.0, 0.0),
                Vector2::new(2.0, 2.0),
                Vector2::new(2.0, 0.0),
                Vector2::new(0.0, 2.0),
            ],
        },
        // Overlapping backtracking edge
        ZoneShape2D::Polygon {
            points: vec![
                Vector2::new(0.0, 0.0),
                Vector2::new(2.0, 0.0),
                Vector2::new(1.0, 0.0),
                Vector2::new(0.0, 1.0),
            ],
        },
    ];
    for shape in invalid_shapes {
        let err = shape.validate().unwrap_err();
        assert_eq!(err.code, ZoneErrorCode::InvalidShape, "{shape:?}");
        assert_eq!(
            ZoneGeometry2D::prepare(&shape, Vec2::ZERO, 0.0, Vec2::ONE)
                .unwrap_err()
                .code,
            ZoneErrorCode::InvalidShape
        );
    }

    assert_eq!(
        ZoneGeometry2D::prepare(
            &ZoneShape2D::Rect { size: Vector2::ONE },
            Vec2::ZERO,
            0.0,
            Vec2::new(1.0, 0.0)
        )
        .unwrap_err()
        .code,
        ZoneErrorCode::InvalidTransform
    );
    assert_eq!(
        ZoneGeometry2D::prepare(&ZoneShape2D::Circle { radius: 1.0 }, Vec2::ZERO, 0.0, Vec2::ZERO)
            .unwrap_err()
            .code,
        ZoneErrorCode::InvalidTransform
    );
    assert_eq!(
        ZoneGeometry2D::prepare(
            &ZoneShape2D::Capsule {
                radius: 1.0,
                half_height: 1.0
            },
            Vec2::ZERO,
            0.0,
            Vec2::new(0.0, 1.0)
        )
        .unwrap_err()
        .code,
        ZoneErrorCode::InvalidTransform
    );

    let bad_zone = Zone2D {
        blend_distance: -0.5,
        ..Zone2D::default()
    };
    assert_eq!(bad_zone.validate().unwrap_err().code, ZoneErrorCode::InvalidValue);
    let bad_weight = Zone2D {
        weight: 1.25,
        ..Zone2D::default()
    };
    assert_eq!(bad_weight.validate().unwrap_err().code, ZoneErrorCode::InvalidValue);
}

#[test]
fn placed_rect_preserves_full_extents_when_reconstructed() {
    let placed = crate::PlacedZone2D::Rect {
        translation: [4.0, 5.0],
        rotation: 0.0,
        half_extents: [3.0, 2.0],
    };
    let geometry = placed.to_geometry().unwrap();
    assert_eq!(
        geometry.bounds(),
        Some(ZoneBounds2D::new(Vec2::new(1.0, 3.0), Vec2::new(7.0, 7.0)))
    );
    assert!(geometry.project(Vec2::new(6.5, 6.5)).inside);
    assert_eq!(geometry.to_placed(), placed);
}
