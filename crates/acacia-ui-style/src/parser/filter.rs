//! The `filter` grammar: what an author writes, and the typed list it means.
//!
//! Every function but `drop-shadow()` takes one amount, and CSS lets that
//! amount be left out. What an omitted amount means is the operation's own
//! identity -- a blur of nothing, a multiplier of one -- so `grayscale()` is
//! `grayscale(1)` and parsing never has to ask the cascade what was meant.

use super::*;
use crate::dimension::{Angle, angle};
use crate::property::{ColorOrCurrent, DropShadow, FilterList, FilterOp};

/// `none | <filter-function>+`: what a box's drawn subtree is passed through.
pub(crate) fn parse_filter<'i>(input: &mut Parser<'i>) -> Result<FilterList, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(FilterList::NONE);
    }
    let mut ops = Vec::new();
    while let Ok(op) = input.try_parse(parse_filter_function) {
        ops.push(op);
    }
    if ops.is_empty() {
        return Err(());
    }
    Ok(FilterList::new(ops))
}

/// One `<filter-function>`.
///
/// A function this engine cannot carry out -- `hue-rotate()`, `invert()`,
/// `sepia()`, a URL filter -- is refused rather than dropped from
/// the list, so a rule asking for one is dropped whole with a diagnostic
/// instead of quietly applying the part that was understood.
fn parse_filter_function<'i>(input: &mut Parser<'i>) -> Result<FilterOp, ()> {
    let name = input.expect_function().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    input
        .parse_nested_block(|inner| -> Result<FilterOp, ParseError<()>> {
            let op = read_filter_function(&name, inner)?;
            if inner.is_exhausted() {
                Ok(op)
            } else {
                Err(ParseError::custom(()))
            }
        })
        .map_err(|_: ParseError<()>| ())
}

fn read_filter_function<'i>(name: &str, input: &mut Parser<'i>) -> Result<FilterOp, ParseError<()>> {
    let op = match name {
        "blur" => FilterOp::Blur(blur_radius(input)?),
        "brightness" => FilterOp::Brightness(amount(input, 1.0)?),
        "contrast" => FilterOp::Contrast(amount(input, 1.0)?),
        "grayscale" => FilterOp::Grayscale(amount(input, 1.0)?.min(1.0)),
        "opacity" => FilterOp::Opacity(amount(input, 1.0)?.min(1.0)),
        "saturate" => FilterOp::Saturate(amount(input, 1.0)?),
        "sepia" => FilterOp::Sepia(amount(input, 1.0)?.min(1.0)),
        "invert" => FilterOp::Invert(amount(input, 1.0)?.min(1.0)),
        "hue-rotate" => FilterOp::HueRotate(hue_angle(input)?),
        "drop-shadow" => FilterOp::DropShadow(drop_shadow(input)?),
        _ => return Err(ParseError::custom(())),
    };
    Ok(op)
}

/// `<length>?`: a blur's standard deviation, in pixels. Percentages are not a
/// blur radius in CSS, because there is nothing for one to be a percentage of.
fn blur_radius<'i>(input: &mut Parser<'i>) -> Result<f32, ParseError<()>> {
    if input.is_exhausted() {
        return Ok(0.0);
    }
    match parse_length_percentage(input) {
        Ok(LengthPercentage::Px(px)) if px >= 0.0 => Ok(px),
        Ok(_) | Err(()) => Err(ParseError::custom(())),
    }
}

/// `<color>? && <length>{2,3}`: the offsets, the blur radius, and the colour,
/// which may come before or after the lengths. An omitted blur is none and an
/// omitted colour is the element's own `color`, as `box-shadow` reads them.
fn drop_shadow<'i>(input: &mut Parser<'i>) -> Result<DropShadow, ParseError<()>> {
    let leading = input.try_parse(parse_color_or_current).ok();
    let offset_x = shadow_length(input)?;
    let offset_y = shadow_length(input)?;
    let blur_radius = input.try_parse(shadow_length).unwrap_or(0.0);
    if blur_radius < 0.0 {
        return Err(ParseError::custom(()));
    }
    let color = match leading {
        Some(color) => color,
        None => input
            .try_parse(parse_color_or_current)
            .unwrap_or(ColorOrCurrent::CurrentColor),
    };
    Ok(DropShadow {
        offset_x,
        offset_y,
        blur_radius,
        color,
    })
}

/// One `<length>` of a shadow, in pixels.
fn shadow_length<'i>(input: &mut Parser<'i>) -> Result<f32, ParseError<()>> {
    match parse_length_percentage(input) {
        Ok(LengthPercentage::Px(px)) => Ok(px),
        Ok(_) | Err(()) => Err(ParseError::custom(())),
    }
}

/// `<number-percentage>?`: how much of the operation to apply, as the
/// multiplier it stands for. A negative amount is refused rather than clamped,
/// because CSS has no meaning for one.
fn amount<'i>(input: &mut Parser<'i>, omitted: f32) -> Result<f32, ParseError<()>> {
    if input.is_exhausted() {
        return Ok(omitted);
    }
    let value = if let Ok(percent) = input.try_parse(|i| i.expect_percentage()) {
        percent
    } else {
        parse_number(input).map_err(|()| ParseError::custom(()))?
    };
    if value < 0.0 {
        return Err(ParseError::custom(()));
    }
    Ok(value)
}

fn hue_angle<'i>(input: &mut Parser<'i>) -> Result<Angle, ParseError<()>> {
    if input.is_exhausted() {
        return Ok(Angle::ZERO);
    }
    if input
        .try_parse(|i| match i.next() {
            Ok(Token::Number { value, .. }) if *value == 0.0 => Ok(()),
            _ => Err(()),
        })
        .is_ok()
    {
        return Ok(Angle::ZERO);
    }
    angle(input).map_err(|()| ParseError::custom(()))
}
