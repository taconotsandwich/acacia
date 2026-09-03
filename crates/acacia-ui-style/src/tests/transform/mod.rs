//! One matrix, composed the way an ancestor chain composes.
//!
//! These tests pin the algebra everything downstream leans on: composition is
//! in the order a subtree is walked, an origin is honoured without the caller
//! re-basing anything, the inverse is what a pointer travels through, and a
//! transform that moves nothing is recognisably identity so consumers can take
//! their cheap path.

use crate::property::LengthPercentage;
use crate::transform::{Transform, TransformOrigin};

/// Two points are the same place, to within the error a few float multiplies
/// leave behind.
fn assert_at(actual: [f32; 2], expected: [f32; 2], what: &str) {
    assert!(
        (actual[0] - expected[0]).abs() < 1.0e-3 && (actual[1] - expected[1]).abs() < 1.0e-3,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn the_identity_transform_moves_nothing_and_says_so() {
    let identity = Transform::IDENTITY;

    assert!(identity.is_identity());
    assert_eq!(identity, Transform::default());
    assert_eq!(identity.apply([12.0, -4.0]), [12.0, -4.0]);
    assert_eq!(
        identity.map_rect([3.0, 5.0, 20.0, 10.0]),
        [3.0, 5.0, 20.0, 10.0]
    );
    assert!(
        !Transform::translation(1.0, 0.0).is_identity(),
        "a transform that moves something is not the identity"
    );
}

#[test]
fn composition_applies_this_transform_before_the_next_one() {
    let scale = Transform::scaling(2.0, 3.0);
    let translate = Transform::translation(10.0, 100.0);

    let scale_then_translate = scale.then(translate);
    let translate_then_scale = translate.then(scale);

    // Scaling first leaves the translation alone; scaling afterwards scales
    // the translation with everything else, which is the whole reason order
    // has to be stated rather than assumed.
    assert_at(
        scale_then_translate.apply([1.0, 1.0]),
        [12.0, 103.0],
        "scale then translate",
    );
    assert_at(
        translate_then_scale.apply([1.0, 1.0]),
        [22.0, 303.0],
        "translate then scale",
    );
    assert_at(
        scale_then_translate.apply([1.0, 1.0]),
        translate.apply(scale.apply([1.0, 1.0])),
        "composition equals applying each in turn",
    );
    assert_eq!(
        Transform::IDENTITY.then(scale),
        scale,
        "composing with the identity changes nothing"
    );
}

#[test]
fn a_transform_about_a_point_leaves_that_point_where_it_was() {
    let centre = [50.0, 20.0];
    let turned = Transform::rotation(std::f32::consts::FRAC_PI_2).about(centre);
    let grown = Transform::scaling(3.0, 3.0).about(centre);

    assert_at(turned.apply(centre), centre, "rotation about a point");
    assert_at(grown.apply(centre), centre, "scale about a point");
    // A quarter turn clockwise takes the point to the right of the centre to
    // the point below it, because the canvas counts y downwards.
    assert_at(
        turned.apply([60.0, 20.0]),
        [50.0, 30.0],
        "a quarter turn clockwise",
    );
}

#[test]
fn the_inverse_undoes_the_transform_and_a_collapsed_one_has_none() {
    let transform = Transform::scaling(2.0, 4.0)
        .then(Transform::rotation(0.7))
        .then(Transform::translation(-30.0, 12.0));
    let inverse = transform.inverse().expect("an invertible transform");

    assert_at(
        inverse.apply(transform.apply([7.0, -3.0])),
        [7.0, -3.0],
        "a point survives the round trip",
    );
    assert_eq!(
        Transform::IDENTITY.inverse(),
        Some(Transform::IDENTITY),
        "the identity undoes itself"
    );
    assert_eq!(
        Transform::scaling(0.0, 1.0).inverse(),
        None,
        "a subtree flattened onto a line cannot be mapped back"
    );
}

#[test]
fn mapping_a_rectangle_is_exact_when_axis_aligned_and_bounds_when_not() {
    let scaled = Transform::scaling(2.0, 0.5).then(Transform::translation(4.0, 6.0));

    assert_eq!(
        scaled.map_rect([0.0, 0.0, 10.0, 20.0]),
        [4.0, 6.0, 20.0, 10.0],
        "translation and scale map a rectangle onto a rectangle"
    );

    // A square turned an eighth of a turn is a diamond, whose bounds are the
    // diagonal wide and the diagonal tall.
    let turned = Transform::rotation(std::f32::consts::FRAC_PI_4);
    let [x, y, width, height] = turned.map_rect([-5.0, -5.0, 10.0, 10.0]);
    let diagonal = 10.0 * std::f32::consts::SQRT_2;
    assert_at(
        [width, height],
        [diagonal, diagonal],
        "the diamond's bounds",
    );
    assert_at([x, y], [-diagonal / 2.0, -diagonal / 2.0], "centred bounds");
}

#[test]
fn an_origin_resolves_against_the_border_box_and_defaults_to_its_centre() {
    assert_eq!(
        TransformOrigin::default().resolve([80.0, 40.0]),
        [40.0, 20.0]
    );
    let corner = TransformOrigin {
        x: LengthPercentage::Px(0.0),
        y: LengthPercentage::Percent(100.0),
    };
    assert_eq!(corner.resolve([80.0, 40.0]), [0.0, 40.0]);
}
