//! The transform grammars: what an author writes, and the typed value it means.
//!
//! The longhands here share one vocabulary. Four of them build the same
//! operations -- a translation, a scale and a rotation, and in `transform` the
//! 3D forms of each -- and the rest name the point all of them happen about
//! and the eye a box's children are seen from. Every one of them parses into
//! the canonical typed value the cascade stores, so a consumer never sees the
//! function syntax the author wrote.

use super::*;
use crate::dimension::{Angle, angle};
use crate::transform::{Perspective, Scale, Transform, TransformList, TransformOp, TransformOrigin, Translate};

/// The centre of an axis, which is what every omitted transform origin is.
const CENTER: LengthPercentage = LengthPercentage::Percent(50.0);

/// `none | <transform-function>+`: the operations a box's subtree is mapped by.
///
/// The list is stored in the order it was written and applied right to left,
/// which is CSS's own reading: `translate(10px) rotate(45deg)` turns the box
/// and then moves the turned box, rather than moving it along a turned axis.
pub(crate) fn parse_transform<'i>(input: &mut Parser<'i>) -> Result<TransformList, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TransformList::NONE);
    }
    let mut ops = Vec::new();
    while let Ok((op, depth)) = input.try_parse(parse_transform_function) {
        ops.push(op);
        ops.extend(depth);
    }
    if ops.is_empty() {
        return Err(());
    }
    Ok(TransformList::new(ops))
}

/// One `<transform-function>`, and the depth half of a `translate3d()`, which
/// is stored as the two translations it is.
///
/// The functions here are the ones the engine can carry through to a matrix
/// and back out again: the two-axis forms, their per-axis spellings, a
/// rotation, and the 3D functions. A 2D `matrix()` or a skew is refused rather
/// than approximated, so a rule asking for one is dropped with a diagnostic.
fn parse_transform_function<'i>(input: &mut Parser<'i>) -> Result<(TransformOp, Option<TransformOp>), ()> {
    let name = input.expect_function().map_err(|_| ())?.clone();
    input
        .parse_nested_block(|inner| {
            let op = match_transform_function(name.as_ref(), inner)?;
            if inner.is_exhausted() {
                Ok(op)
            } else {
                Err(ParseError::custom(()))
            }
        })
        .map_err(|_: ParseError<()>| ())
}

/// The operation the function named `name` writes, read from its arguments.
fn match_transform_function<'i>(
    name: &str,
    input: &mut Parser<'i>,
) -> Result<(TransformOp, Option<TransformOp>), ParseError<()>> {
    if let Some(written) = match_transform_function_3d(name, input)? {
        return Ok(written);
    }
    let zero = LengthPercentage::Px(0.0);
    let op = if name.eq_ignore_ascii_case("translate") {
        let x = parse_length_percentage(input).map_err(|()| ParseError::custom(()))?;
        let y = match second_argument(input, parse_length_percentage)? {
            Some(y) => y,
            None => zero,
        };
        TransformOp::Translate(x, y)
    } else if name.eq_ignore_ascii_case("translatex") {
        TransformOp::Translate(
            parse_length_percentage(input).map_err(|()| ParseError::custom(()))?,
            zero,
        )
    } else if name.eq_ignore_ascii_case("translatey") {
        TransformOp::Translate(
            zero,
            parse_length_percentage(input).map_err(|()| ParseError::custom(()))?,
        )
    } else if name.eq_ignore_ascii_case("scale") {
        let x = parse_number(input).map_err(|()| ParseError::custom(()))?;
        // One argument scales both axes by it, which is what makes `scale(2)`
        // a uniform scale rather than a stretch along x.
        let y = second_argument(input, parse_number)?.unwrap_or(x);
        TransformOp::Scale(x, y)
    } else if name.eq_ignore_ascii_case("scalex") {
        TransformOp::Scale(parse_number(input).map_err(|()| ParseError::custom(()))?, 1.0)
    } else if name.eq_ignore_ascii_case("scaley") {
        TransformOp::Scale(1.0, parse_number(input).map_err(|()| ParseError::custom(()))?)
    } else if name.eq_ignore_ascii_case("rotate") || name.eq_ignore_ascii_case("rotatez") {
        TransformOp::Rotate(angle(input).map_err(|()| ParseError::custom(()))?)
    } else if name.eq_ignore_ascii_case("skew") {
        let ax = angle(input).map_err(|()| ParseError::custom(()))?;
        let ay = second_argument(input, angle)?.unwrap_or(Angle::ZERO);
        skew_op(ax, ay)?
    } else if name.eq_ignore_ascii_case("skewx") {
        skew_op(angle(input).map_err(|()| ParseError::custom(()))?, Angle::ZERO)?
    } else if name.eq_ignore_ascii_case("skewy") {
        skew_op(Angle::ZERO, angle(input).map_err(|()| ParseError::custom(()))?)?
    } else if name.eq_ignore_ascii_case("matrix") {
        let mut affine = [0.0; 6];
        for (index, entry) in affine.iter_mut().enumerate() {
            if index > 0 {
                comma(input)?;
            }
            *entry = parse_number(input).map_err(|()| ParseError::custom(()))?;
        }
        TransformOp::Matrix3d(Transform::from_affine(affine).matrix())
    } else {
        return Err(ParseError::custom(()));
    };
    Ok((op, None))
}

fn skew_op(ax: Angle, ay: Angle) -> Result<TransformOp, ParseError<()>> {
    let tx = ax.radians().tan();
    let ty = ay.radians().tan();
    if !tx.is_finite() || !ty.is_finite() {
        return Err(ParseError::custom(()));
    }
    Ok(TransformOp::Matrix3d(
        Transform::from_affine([1.0, ty, tx, 1.0, 0.0, 0.0]).matrix(),
    ))
}

/// The 3D function named `name` read from its arguments, or `None` when
/// `name` is no 3D function.
fn match_transform_function_3d<'i>(
    name: &str,
    input: &mut Parser<'i>,
) -> Result<Option<(TransformOp, Option<TransformOp>)>, ParseError<()>> {
    let fail = |()| ParseError::custom(());
    let name = name.to_ascii_lowercase();
    let op = match name.as_str() {
        "translate3d" => {
            let x = parse_length_percentage(input).map_err(fail)?;
            comma(input)?;
            let y = parse_length_percentage(input).map_err(fail)?;
            comma(input)?;
            let z = parse_length(input).map_err(fail)?;
            return Ok(Some((TransformOp::Translate(x, y), Some(TransformOp::TranslateZ(z)))));
        }
        "translatez" => TransformOp::TranslateZ(parse_length(input).map_err(fail)?),
        "scale3d" => {
            let x = parse_number(input).map_err(fail)?;
            comma(input)?;
            let y = parse_number(input).map_err(fail)?;
            comma(input)?;
            TransformOp::Scale3d(x, y, parse_number(input).map_err(fail)?)
        }
        "scalez" => TransformOp::Scale3d(1.0, 1.0, parse_number(input).map_err(fail)?),
        "rotatex" => TransformOp::Rotate3d([1.0, 0.0, 0.0], angle(input).map_err(fail)?),
        "rotatey" => TransformOp::Rotate3d([0.0, 1.0, 0.0], angle(input).map_err(fail)?),
        "rotate3d" => {
            let mut axis = [0.0; 3];
            for component in &mut axis {
                *component = parse_number(input).map_err(fail)?;
                comma(input)?;
            }
            TransformOp::Rotate3d(axis, angle(input).map_err(fail)?)
        }
        "perspective" => {
            let distance = parse_length(input).map_err(fail)?;
            if distance < 0.0 {
                return Err(ParseError::custom(()));
            }
            TransformOp::Perspective(distance)
        }
        "matrix3d" => {
            let mut matrix = [0.0; 16];
            for (index, entry) in matrix.iter_mut().enumerate() {
                if index > 0 {
                    comma(input)?;
                }
                *entry = parse_number(input).map_err(fail)?;
            }
            TransformOp::Matrix3d(matrix)
        }
        _ => return Ok(None),
    };
    Ok(Some((op, None)))
}

/// The comma between two arguments, which every multi-argument 3D function
/// requires.
fn comma<'i>(input: &mut Parser<'i>) -> Result<(), ParseError<()>> {
    input.expect_comma().map_err(|_| ParseError::custom(()))
}

/// A `<length>`: pixels, never a percentage, because the depth axis and the
/// eye's distance have no box size to be a percentage of.
fn parse_length<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) => Ok(value),
        LengthPercentage::Percent(_) | LengthPercentage::Calc(_) => Err(()),
    }
}

/// `none | <length [0,inf]>`: how far in front of a box the eye its children
/// are seen from stands.
pub(crate) fn parse_perspective<'i>(input: &mut Parser<'i>) -> Result<Perspective, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Perspective::None);
    }
    let distance = parse_length(input)?;
    if distance < 0.0 {
        return Err(());
    }
    Ok(Perspective::Distance(distance))
}

/// The second argument of a two-argument transform function, when it was
/// written. A comma with nothing after it is an error, not an omission.
fn second_argument<'i, T>(
    input: &mut Parser<'i>,
    parse: fn(&mut Parser<'i>) -> Result<T, ()>,
) -> Result<Option<T>, ParseError<()>> {
    if input.try_parse(|i| i.expect_comma()).is_err() {
        return Ok(None);
    }
    parse(input).map(Some).map_err(|()| ParseError::custom(()))
}

/// `none | <length-percentage> <length-percentage>?`: the movement a box makes
/// without its `transform` restating anything else.
pub(crate) fn parse_translate<'i>(input: &mut Parser<'i>) -> Result<Translate, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Translate::default());
    }
    let x = parse_length_percentage(input)?;
    let y = input
        .try_parse(parse_length_percentage)
        .unwrap_or(LengthPercentage::Px(0.0));
    Ok(Translate { x, y })
}

/// `none | <number>{1,2}`: the scale a box takes without its `transform`
/// restating anything else. One number scales both axes.
pub(crate) fn parse_scale<'i>(input: &mut Parser<'i>) -> Result<Scale, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Scale::default());
    }
    let x = parse_number(input)?;
    let y = input.try_parse(parse_number).unwrap_or(x);
    Ok(Scale { x, y })
}

/// `none | <angle>`: the rotation a box takes without its `transform`
/// restating anything else.
pub(crate) fn parse_rotate<'i>(input: &mut Parser<'i>) -> Result<Angle, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Angle::ZERO);
    }
    angle(input)
}

/// `[ left | center | right | <length-percentage> ]
///  [ top | center | bottom | <length-percentage> ]?`, plus the keyword-only
/// pair written the other way round.
///
/// A single value names the horizontal axis and leaves the vertical one
/// centred, unless it is a vertical keyword. Two values name an axis each, and
/// only two keywords may be written in the reverse order: `top 30%` names no
/// axis pair and is refused, exactly as CSS refuses it.
pub(crate) fn parse_transform_origin<'i>(input: &mut Parser<'i>) -> Result<TransformOrigin, ()> {
    let first = parse_origin_component(input)?;
    let Ok(second) = input.try_parse(parse_origin_component) else {
        return Ok(match first {
            OriginComponent::Vertical(y) => TransformOrigin { x: CENTER, y },
            OriginComponent::Horizontal(x) | OriginComponent::Center(x) | OriginComponent::Length(x) => {
                TransformOrigin { x, y: CENTER }
            }
        });
    };
    match (first, second) {
        (
            OriginComponent::Horizontal(x) | OriginComponent::Center(x) | OriginComponent::Length(x),
            OriginComponent::Vertical(y) | OriginComponent::Center(y) | OriginComponent::Length(y),
        ) => Ok(TransformOrigin { x, y }),
        (OriginComponent::Vertical(y), OriginComponent::Horizontal(x) | OriginComponent::Center(x))
        | (OriginComponent::Center(y), OriginComponent::Horizontal(x)) => Ok(TransformOrigin { x, y }),
        _ => Err(()),
    }
}

/// One written component of a transform origin, and which axis it may name.
#[derive(Clone, Copy)]
enum OriginComponent {
    /// `left` or `right`.
    Horizontal(LengthPercentage),
    /// `top` or `bottom`.
    Vertical(LengthPercentage),
    /// `center`, which names either axis.
    Center(LengthPercentage),
    /// A length or percentage, which names either axis but may not be written
    /// after a vertical keyword.
    Length(LengthPercentage),
}

fn parse_origin_component<'i>(input: &mut Parser<'i>) -> Result<OriginComponent, ()> {
    if let Ok(component) = input.try_parse(|i| {
        let ident = i.expect_ident().map_err(|_| ())?;
        match_origin_keyword(ident.as_ref()).ok_or(())
    }) {
        return Ok(component);
    }
    parse_length_percentage(input).map(OriginComponent::Length)
}

fn match_origin_keyword(ident: &str) -> Option<OriginComponent> {
    let start = LengthPercentage::Percent(0.0);
    let end = LengthPercentage::Percent(100.0);
    match ident.to_ascii_lowercase().as_str() {
        "left" => Some(OriginComponent::Horizontal(start)),
        "right" => Some(OriginComponent::Horizontal(end)),
        "top" => Some(OriginComponent::Vertical(start)),
        "bottom" => Some(OriginComponent::Vertical(end)),
        "center" => Some(OriginComponent::Center(CENTER)),
        _ => None,
    }
}
