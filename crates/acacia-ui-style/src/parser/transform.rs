//! The transform grammars: what an author writes, and the typed value it means.
//!
//! Five longhands share this module because they share one vocabulary. Four of
//! them build the same three operations -- a translation, a scale and a
//! rotation -- and the fifth names the point all of them happen about. Every
//! one of them parses into the canonical typed value the cascade stores, so a
//! consumer never sees the function syntax the author wrote.

use super::*;
use crate::dimension::{angle, Angle};
use crate::transform::{Scale, TransformList, TransformOp, TransformOrigin, Translate};

/// The centre of an axis, which is what every omitted transform origin is.
const CENTER: LengthPercentage = LengthPercentage::Percent(50.0);

/// `none | <transform-function>+`: the operations a box's subtree is mapped by.
///
/// The list is stored in the order it was written and applied right to left,
/// which is CSS's own reading: `translate(10px) rotate(45deg)` turns the box
/// and then moves the turned box, rather than moving it along a turned axis.
pub(crate) fn parse_transform<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TransformList, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TransformList::NONE);
    }
    let mut ops = Vec::new();
    loop {
        match input.try_parse(parse_transform_function) {
            Ok(op) => ops.push(op),
            Err(()) => break,
        }
    }
    if ops.is_empty() {
        return Err(());
    }
    Ok(TransformList::new(ops))
}

/// One `<transform-function>`.
///
/// The functions here are the ones the engine can carry through to a matrix
/// and back out again: the two-axis forms, their per-axis spellings, and a
/// rotation. A `matrix()`, a skew or a 3D function is refused rather than
/// approximated, so a rule asking for one is dropped with a diagnostic.
fn parse_transform_function<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TransformOp, ()> {
    let name = input.expect_function().map_err(|_| ())?.clone();
    input
        .parse_nested_block(|inner| {
            let op = match_transform_function(name.as_ref(), inner)?;
            if inner.is_exhausted() {
                Ok(op)
            } else {
                Err(inner.new_custom_error(()))
            }
        })
        .map_err(|_: ParseError<'i, ()>| ())
}

/// The operation the function named `name` writes, read from its arguments.
fn match_transform_function<'i, 't>(
    name: &str,
    input: &mut Parser<'i, 't>,
) -> Result<TransformOp, ParseError<'i, ()>> {
    let zero = LengthPercentage::Px(0.0);
    let op = if name.eq_ignore_ascii_case("translate") {
        let x = parse_length_percentage(input).map_err(|()| basic_error(input))?;
        let y = match second_argument(input, parse_length_percentage)? {
            Some(y) => y,
            None => zero,
        };
        TransformOp::Translate(x, y)
    } else if name.eq_ignore_ascii_case("translatex") {
        TransformOp::Translate(
            parse_length_percentage(input).map_err(|()| basic_error(input))?,
            zero,
        )
    } else if name.eq_ignore_ascii_case("translatey") {
        TransformOp::Translate(
            zero,
            parse_length_percentage(input).map_err(|()| basic_error(input))?,
        )
    } else if name.eq_ignore_ascii_case("scale") {
        let x = parse_number(input).map_err(|()| basic_error(input))?;
        // One argument scales both axes by it, which is what makes `scale(2)`
        // a uniform scale rather than a stretch along x.
        let y = second_argument(input, parse_number)?.unwrap_or(x);
        TransformOp::Scale(x, y)
    } else if name.eq_ignore_ascii_case("scalex") {
        TransformOp::Scale(parse_number(input).map_err(|()| basic_error(input))?, 1.0)
    } else if name.eq_ignore_ascii_case("scaley") {
        TransformOp::Scale(1.0, parse_number(input).map_err(|()| basic_error(input))?)
    } else if name.eq_ignore_ascii_case("rotate") {
        TransformOp::Rotate(angle(input).map_err(|()| basic_error(input))?)
    } else {
        return Err(basic_error(input));
    };
    Ok(op)
}

/// The second argument of a two-argument transform function, when it was
/// written. A comma with nothing after it is an error, not an omission.
fn second_argument<'i, 't, T>(
    input: &mut Parser<'i, 't>,
    parse: fn(&mut Parser<'i, 't>) -> Result<T, ()>,
) -> Result<Option<T>, ParseError<'i, ()>> {
    if input.try_parse(|i| i.expect_comma()).is_err() {
        return Ok(None);
    }
    parse(input).map(Some).map_err(|()| basic_error(input))
}

/// The error a value grammar's refusal becomes inside a nested block.
fn basic_error<'i, 't>(input: &Parser<'i, 't>) -> ParseError<'i, ()> {
    input.new_custom_error(())
}

/// `none | <length-percentage> <length-percentage>?`: the movement a box makes
/// without its `transform` restating anything else.
pub(crate) fn parse_translate<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Translate, ()> {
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
pub(crate) fn parse_scale<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Scale, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Scale::default());
    }
    let x = parse_number(input)?;
    let y = input.try_parse(parse_number).unwrap_or(x);
    Ok(Scale { x, y })
}

/// `none | <angle>`: the rotation a box takes without its `transform`
/// restating anything else.
pub(crate) fn parse_rotate<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Angle, ()> {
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
pub(crate) fn parse_transform_origin<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<TransformOrigin, ()> {
    let first = parse_origin_component(input)?;
    let Ok(second) = input.try_parse(parse_origin_component) else {
        return Ok(match first {
            OriginComponent::Vertical(y) => TransformOrigin { x: CENTER, y },
            OriginComponent::Horizontal(x)
            | OriginComponent::Center(x)
            | OriginComponent::Length(x) => TransformOrigin { x, y: CENTER },
        });
    };
    match (first, second) {
        (
            OriginComponent::Horizontal(x)
            | OriginComponent::Center(x)
            | OriginComponent::Length(x),
            OriginComponent::Vertical(y) | OriginComponent::Center(y) | OriginComponent::Length(y),
        ) => Ok(TransformOrigin { x, y }),
        (
            OriginComponent::Vertical(y),
            OriginComponent::Horizontal(x) | OriginComponent::Center(x),
        ) => Ok(TransformOrigin { x, y }),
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

fn parse_origin_component<'i, 't>(input: &mut Parser<'i, 't>) -> Result<OriginComponent, ()> {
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
    match ident {
        "left" => Some(OriginComponent::Horizontal(start)),
        "right" => Some(OriginComponent::Horizontal(end)),
        "top" => Some(OriginComponent::Vertical(start)),
        "bottom" => Some(OriginComponent::Vertical(end)),
        "center" => Some(OriginComponent::Center(CENTER)),
        _ => None,
    }
}
