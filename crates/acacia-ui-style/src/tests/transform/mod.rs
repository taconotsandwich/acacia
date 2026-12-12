//! One matrix, composed the way an ancestor chain composes.
//!
//! These tests pin the algebra everything downstream leans on: composition is
//! in the order a subtree is walked, an origin is honoured without the caller
//! re-basing anything, the inverse is what a pointer travels through, and a
//! transform that moves nothing is recognisably identity so consumers can take
//! their cheap path.

use crate::computed::ComputedStyle;
use crate::dimension::Angle;
use crate::property::LengthPercentage;
use crate::property::registry::descriptor_by_name;
use crate::transform::{Perspective, Scale, Transform, TransformList, TransformOp, TransformOrigin, Translate};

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
    assert_eq!(identity.map_rect([3.0, 5.0, 20.0, 10.0]), [3.0, 5.0, 20.0, 10.0]);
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
    assert_at(turned.apply([60.0, 20.0]), [50.0, 30.0], "a quarter turn clockwise");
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
    assert_at([width, height], [diagonal, diagonal], "the diamond's bounds");
    assert_at([x, y], [-diagonal / 2.0, -diagonal / 2.0], "centred bounds");
}

#[test]
fn an_origin_resolves_against_the_border_box_and_defaults_to_its_centre() {
    assert_eq!(TransformOrigin::default().resolve([80.0, 40.0]), [40.0, 20.0]);
    let corner = TransformOrigin {
        x: LengthPercentage::Px(0.0),
        y: LengthPercentage::Percent(100.0),
    };
    assert_eq!(corner.resolve([80.0, 40.0]), [0.0, 40.0]);
}

/// A computed style with the named longhands set from the CSS an author would
/// have written, so these tests exercise the grammar and the cascade rather
/// than a hand-built matrix.
fn styled(declarations: &[(&str, &str)]) -> ComputedStyle {
    let mut style = ComputedStyle::default();
    for (name, value) in declarations {
        let row = descriptor_by_name(name).unwrap_or_else(|| panic!("`{name}` is a longhand"));
        let parsed = row
            .parse_value(value)
            .unwrap_or_else(|error| panic!("`{name}: {value}` must parse: {error}"));
        row.apply(&mut style, &parsed);
    }
    style
}

/// The origin one authored `transform-origin` computes to.
fn origin(value: &str) -> TransformOrigin {
    styled(&[("transform-origin", value)]).transform_origin
}

#[test]
fn a_transform_list_applies_its_functions_in_the_order_they_are_written() {
    let style = styled(&[("transform", "translate(10px) scale(2)")]);

    assert_eq!(
        style.transform.ops(),
        [
            TransformOp::Translate(LengthPercentage::Px(10.0), LengthPercentage::Px(0.0)),
            TransformOp::Scale(2.0, 2.0),
        ],
        "an omitted argument takes the value CSS gives it"
    );
    // The rightmost function is the one a point meets first, so the point is
    // scaled about the origin and the whole result is then moved.
    assert_at(
        style.resolved_transform([100.0, 100.0]).apply([5.0, 0.0]),
        [20.0, 0.0],
        "scaled, then moved",
    );
}

#[test]
fn a_percentage_inside_a_transform_resolves_against_the_border_box() {
    let style = styled(&[("transform", "translate(50%, 100%)")]);

    assert_at(
        style.resolved_transform([200.0, 50.0]).apply([0.0, 0.0]),
        [100.0, 50.0],
        "a percentage translation is of the box's own size",
    );
}

#[test]
fn the_individual_properties_apply_outside_the_transform_list() {
    let style = styled(&[("transform", "translate(10px)"), ("scale", "2")]);

    assert_eq!(style.scale, Scale { x: 2.0, y: 2.0 }, "one number scales both");
    // CSS composes `translate * rotate * scale * transform`, so the list moves
    // the point first and the individual scale grows what the list produced.
    assert_at(
        style.resolved_transform([100.0, 100.0]).apply([0.0, 0.0]),
        [20.0, 0.0],
        "the list runs before the individual properties",
    );
}

#[test]
fn a_rotation_never_turns_the_translation_that_follows_it() {
    let style = styled(&[("rotate", "90deg"), ("translate", "10px 0")]);

    assert_eq!(
        style.translate,
        Translate {
            x: LengthPercentage::Px(10.0),
            y: LengthPercentage::Px(0.0)
        }
    );
    assert_at(
        style.resolved_transform([100.0, 100.0]).apply([10.0, 0.0]),
        [10.0, 10.0],
        "rotated about the origin, then moved along the unrotated axes",
    );
}

#[test]
fn a_style_that_authors_no_transform_resolves_to_the_identity() {
    let style = ComputedStyle::default();

    assert_eq!(style.transform, TransformList::NONE);
    assert!(style.resolved_transform([100.0, 40.0]).is_identity());
    assert!(
        styled(&[("transform", "none"), ("scale", "none"), ("rotate", "none")])
            .resolved_transform([100.0, 40.0])
            .is_identity(),
        "`none` says the same thing the initial value does"
    );
}

#[test]
fn an_origin_is_written_as_keywords_or_lengths_and_only_keywords_may_be_reversed() {
    let top_left = TransformOrigin {
        x: LengthPercentage::Percent(0.0),
        y: LengthPercentage::Percent(0.0),
    };

    assert_eq!(origin("left top"), top_left);
    assert_eq!(origin("top left"), top_left, "two keywords may be reversed");
    assert_eq!(
        origin("center left"),
        TransformOrigin {
            x: LengthPercentage::Percent(0.0),
            y: LengthPercentage::Percent(50.0),
        },
        "`center` paired with a horizontal keyword reverses too"
    );
    assert_eq!(
        origin("center right"),
        TransformOrigin {
            x: LengthPercentage::Percent(100.0),
            y: LengthPercentage::Percent(50.0),
        }
    );
    assert_at(
        origin("30% top").resolve([200.0, 50.0]),
        [60.0, 0.0],
        "a length names the horizontal axis a keyword left free",
    );
    assert_eq!(
        origin("right"),
        TransformOrigin {
            x: LengthPercentage::Percent(100.0),
            y: LengthPercentage::Percent(50.0)
        },
        "one value leaves the other axis centred"
    );
    assert!(
        descriptor_by_name("transform-origin")
            .expect("`transform-origin` is a longhand")
            .parse_value("top 30%")
            .is_err(),
        "a length may not follow a vertical keyword"
    );
}

#[test]
fn a_transform_function_the_engine_does_not_implement_is_refused() {
    let row = descriptor_by_name("transform").expect("`transform` is a longhand");

    for refused in ["scale()", "rotate(4)", "translate(10px 20px)", ""] {
        assert!(
            row.parse_value(refused).is_err(),
            "`transform: {refused}` is not a transform this engine draws"
        );
    }

    assert!(row.parse_value("matrix(1, 0, 0, 1, 0, 0)").is_ok());
    assert!(row.parse_value("translate(10px, 20px) skew(4deg)").is_ok());
    assert!(row.parse_value("skewX(15deg) skewY(-10deg)").is_ok());
    assert_eq!(
        styled(&[("transform", "matrix(1, 0, 0, 1, 10, 20)")]).transform,
        TransformList::new(vec![TransformOp::Matrix3d(
            Transform::from_affine([1.0, 0.0, 0.0, 1.0, 10.0, 20.0]).matrix()
        )])
    );
}

#[test]
fn the_3d_functions_are_stored_one_way_each() {
    let style = styled(&[(
        "transform",
        "translate3d(1px, 10%, 3px) rotateX(90deg) rotateZ(10deg) scaleZ(2) perspective(400px)",
    )]);

    assert_eq!(
        style.transform.ops(),
        [
            TransformOp::Translate(LengthPercentage::Px(1.0), LengthPercentage::Percent(10.0)),
            TransformOp::TranslateZ(3.0),
            TransformOp::Rotate3d([1.0, 0.0, 0.0], Angle::from_degrees(90.0).unwrap()),
            TransformOp::Rotate(Angle::from_degrees(10.0).unwrap()),
            TransformOp::Scale3d(1.0, 1.0, 2.0),
            TransformOp::Perspective(400.0),
        ],
        "`translate3d()` is the two translations it is, `rotateZ()` the turn in the plane"
    );
    assert!(
        style.resolved_transform([10.0, 10.0]).affine().is_none(),
        "a tilt leaves the plane"
    );

    let identity = styled(&[("transform", "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)")]);
    assert!(identity.resolved_transform([10.0, 10.0]).is_identity());
    assert_eq!(
        styled(&[("perspective", "250px"), ("backface-visibility", "hidden")]).perspective,
        Perspective::Distance(250.0)
    );
}

#[test]
fn a_3d_function_written_wrongly_is_refused() {
    let row = descriptor_by_name("transform").expect("`transform` is a longhand");

    for refused in [
        "translateZ(10%)",
        "translate3d(1px, 2px)",
        "translate3d(1px 2px 3px)",
        "rotate3d(1, 0, 0)",
        "rotateX(1)",
        "perspective(-1px)",
        "perspective(none)",
        "scale3d(1, 2)",
        "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0)",
    ] {
        assert!(
            row.parse_value(refused).is_err(),
            "`transform: {refused}` is not a 3D transform as CSS writes one"
        );
    }
    let perspective = descriptor_by_name("perspective").expect("`perspective` is a longhand");
    for refused in ["-4px", "10%", "auto"] {
        assert!(perspective.parse_value(refused).is_err(), "`perspective: {refused}`");
    }
}
