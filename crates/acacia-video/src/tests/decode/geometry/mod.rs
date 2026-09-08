use super::*;

/// Where the four corners of the displayed picture land in coded coordinates,
/// in the order top-left, top-right, bottom-right, bottom-left.
///
/// Corners rather than matrix entries because a transform is only wrong in
/// terms of where it sends things, and a test that restates the arithmetic
/// would pass against the same mistake twice.
fn corners(geometry: DisplayGeometry) -> [[f32; 2]; 4] {
    corners_of(geometry, [1.0, 1.0])
}

fn corners_of(geometry: DisplayGeometry, coded: [f32; 2]) -> [[f32; 2]; 4] {
    let m = geometry.sample_transform(coded);
    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|[x, y]| {
        [
            ((m[0] * x + m[2] * y + m[4]) * 100.0).round() / 100.0,
            ((m[1] * x + m[3] * y + m[5]) * 100.0).round() / 100.0,
        ]
    })
}

#[test]
fn the_identity_shows_the_coded_picture_as_it_is() {
    let geometry = DisplayGeometry::default();
    assert!(geometry.is_identity());
    assert_eq!(
        geometry.sample_transform([1920.0, 1080.0]),
        IDENTITY_TRANSFORM
    );
    assert_eq!(geometry.display_size([1920.0, 1080.0]), [1920.0, 1080.0]);
}

/// A quarter turn clockwise puts the coded picture's bottom-left corner at the
/// displayed top-left: turning a picture right moves its left edge to the top.
#[test]
fn a_quarter_turn_clockwise_lifts_the_coded_bottom_left_to_the_top_left() {
    let geometry = DisplayGeometry {
        rotation: Rotation::Cw90,
        ..Default::default()
    };
    assert_eq!(
        corners(geometry),
        [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]
    );
    assert_eq!(geometry.display_size([1920.0, 1080.0]), [1080.0, 1920.0]);
}

#[test]
fn the_three_turns_agree_with_turning_three_times() {
    let turn = |rotation| {
        corners(DisplayGeometry {
            rotation,
            ..Default::default()
        })
    };
    // Each turn is the one before it with its corners shifted round by one,
    // which is what "the same turn again" means for a square's corners.
    let none = turn(Rotation::None);
    for (rotation, shift) in [
        (Rotation::Cw90, 1),
        (Rotation::Cw180, 2),
        (Rotation::Cw270, 3),
    ] {
        let turned = turn(rotation);
        for corner in 0..4 {
            assert_eq!(
                turned[corner],
                none[(corner + 4 - shift) % 4],
                "{rotation:?} corner {corner}"
            );
        }
    }
}

#[test]
fn a_mirror_exchanges_the_left_and_right_edges() {
    let geometry = DisplayGeometry {
        mirrored: true,
        ..Default::default()
    };
    assert_eq!(
        corners(geometry),
        [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
    );
}

/// The mirror is applied in coded space, before the rotation. Applying it
/// after would flip the displayed x axis, which for a quarter turn is the
/// coded *y* axis -- a different picture, and the one a naive composition
/// produces.
#[test]
fn a_mirror_under_a_quarter_turn_flips_the_coded_axis_not_the_displayed_one() {
    let geometry = DisplayGeometry {
        rotation: Rotation::Cw90,
        mirrored: true,
        ..Default::default()
    };
    assert_eq!(
        corners(geometry),
        [[1.0, 1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0]]
    );
}

#[test]
fn a_crop_maps_the_displayed_corners_onto_the_visible_rectangle() {
    let geometry = DisplayGeometry {
        crop: CropRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        ..Default::default()
    };
    let coded = [1920.0, 1088.0];
    assert_eq!(geometry.display_size(coded), [1920.0, 1080.0]);
    let m = geometry.sample_transform(coded);
    // 1080 of 1088 coded rows, starting at the top.
    assert!((m[3] - 1080.0 / 1088.0).abs() < 1e-6, "{m:?}");
    assert_eq!([m[4], m[5]], [0.0, 0.0]);
    assert!(!geometry.is_identity(), "a crop that trims rows is not one");

    // The same rectangle stated against a picture that is already exactly that
    // size trims nothing, which is what a container repeating the coded size
    // as a display size means.
    assert_eq!(
        geometry.sample_transform([1920.0, 1080.0]),
        IDENTITY_TRANSFORM
    );
}

/// A crop reaching outside the coded picture would sample past a plane's own
/// edge, which is a stretched row rather than a visible error.
#[test]
fn a_crop_outside_the_coded_picture_is_clamped_rather_than_trusted() {
    let geometry = DisplayGeometry {
        crop: CropRect {
            x: -50.0,
            y: 10.0,
            width: 10_000.0,
            height: 10_000.0,
        },
        ..Default::default()
    };
    let m = geometry.sample_transform([640.0, 480.0]);
    assert!(m.iter().all(|value| value.is_finite()), "{m:?}");
    for [x, y] in corners_of(geometry, [640.0, 480.0]) {
        assert!(
            (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y),
            "{x} {y}"
        );
    }
    // A crop with no area at all falls back to the whole picture rather than
    // to a degenerate transform that samples one texel across the quad.
    let empty = DisplayGeometry {
        crop: CropRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 100.0,
        },
        ..Default::default()
    };
    assert_eq!(empty.sample_transform([640.0, 480.0]), IDENTITY_TRANSFORM);

    // And a coded picture with no area has nothing to normalize a crop
    // against, so it takes the identity rather than dividing by zero.
    assert_eq!(geometry.sample_transform([0.0, 0.0]), IDENTITY_TRANSFORM);
}

/// A non-square pixel changes the shape the picture is drawn at and not which
/// texel a point of it comes from, so it belongs to the display size alone.
/// Applying it in the sampler as well would scale the picture twice.
#[test]
fn the_pixel_aspect_ratio_changes_the_display_size_and_not_the_sampling() {
    let geometry = DisplayGeometry {
        pixel_aspect_ratio: 4.0 / 3.0,
        ..Default::default()
    };
    assert_eq!(geometry.display_size([720.0, 480.0]), [960.0, 480.0]);
    assert_eq!(
        geometry.sample_transform([720.0, 480.0]),
        IDENTITY_TRANSFORM
    );
    assert!(!geometry.is_identity());
}

/// A quarter turn exchanges the axes after the pixel aspect ratio has widened
/// one of them, so an anamorphic clip shot sideways is 480 by 960 rather than
/// 640 by 720.
#[test]
fn a_turn_exchanges_the_axes_after_the_pixel_aspect_ratio_widened_one() {
    let geometry = DisplayGeometry {
        rotation: Rotation::Cw90,
        pixel_aspect_ratio: 4.0 / 3.0,
        ..Default::default()
    };
    assert_eq!(geometry.display_size([720.0, 480.0]), [480.0, 960.0]);
}

#[test]
fn a_coded_picture_with_no_area_has_no_display_size_to_compute() {
    let geometry = DisplayGeometry {
        rotation: Rotation::Cw90,
        pixel_aspect_ratio: 2.0,
        ..Default::default()
    };
    assert_eq!(geometry.display_size([0.0, 0.0]), [0.0, 0.0]);
}

#[test]
fn only_quarter_turns_are_accepted() {
    for (degrees, expected) in [
        (0.0, Some(Rotation::None)),
        (90.0, Some(Rotation::Cw90)),
        (180.0, Some(Rotation::Cw180)),
        (270.0, Some(Rotation::Cw270)),
        (-90.0, Some(Rotation::Cw270)),
        (450.0, Some(Rotation::Cw90)),
        (89.999_999, Some(Rotation::Cw90)),
        (30.0, None),
        (45.0, None),
        (-135.0, None),
    ] {
        assert_eq!(
            Rotation::from_degrees_clockwise(degrees),
            expected,
            "{degrees}"
        );
    }
}

/// Composition applies the right transform first, so a fit that halves the
/// quad and a turn that rotates the picture reach the same corner as doing
/// each by hand in that order.
#[test]
fn composition_applies_the_right_transform_first() {
    let half = [0.5, 0.0, 0.0, 0.5, 0.25, 0.25];
    let turn = DisplayGeometry {
        rotation: Rotation::Cw90,
        ..Default::default()
    }
    .sample_transform([64.0, 64.0]);
    let both = compose(turn, half);
    let apply =
        |m: [f32; 6], [x, y]: [f32; 2]| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
    for point in [[0.0, 0.0], [1.0, 0.0], [0.5, 0.25], [1.0, 1.0]] {
        let stepwise = apply(turn, apply(half, point));
        let composed = apply(both, point);
        assert!(
            (stepwise[0] - composed[0]).abs() < 1e-6 && (stepwise[1] - composed[1]).abs() < 1e-6,
            "{point:?}: {stepwise:?} vs {composed:?}"
        );
    }
    assert_eq!(compose(IDENTITY_TRANSFORM, half), half);
    assert_eq!(compose(half, IDENTITY_TRANSFORM), half);
}
