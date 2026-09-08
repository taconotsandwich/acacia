//! The `filter` grammar: what an author writes, and the typed list it means.
//!
//! Every function here takes one amount, and CSS lets that amount be left out.
//! What an omitted amount means is the operation's own identity -- a blur of
//! nothing, a multiplier of one -- so `grayscale()` is `grayscale(1)` and
//! parsing never has to ask the cascade what was meant.

use super::*;
use crate::property::{FilterList, FilterOp};

/// `none | <filter-function>+`: what a box's drawn subtree is passed through.
pub(crate) fn parse_filter<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FilterList, ()> {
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
/// A function this engine cannot carry out -- `drop-shadow()`, `hue-rotate()`,
/// `invert()`, `sepia()`, a URL filter -- is refused rather than dropped from
/// the list, so a rule asking for one is dropped whole with a diagnostic
/// instead of quietly applying the part that was understood.
fn parse_filter_function<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FilterOp, ()> {
    let name = input
        .expect_function()
        .map_err(|_| ())?
        .as_ref()
        .to_ascii_lowercase();
    input
        .parse_nested_block(|inner| -> Result<FilterOp, ParseError<'_, ()>> {
            let op = read_filter_function(&name, inner)?;
            if inner.is_exhausted() {
                Ok(op)
            } else {
                Err(inner.new_custom_error(()))
            }
        })
        .map_err(|_: ParseError<'i, ()>| ())
}

fn read_filter_function<'i, 't>(
    name: &str,
    input: &mut Parser<'i, 't>,
) -> Result<FilterOp, ParseError<'i, ()>> {
    let op = match name {
        "blur" => FilterOp::Blur(blur_radius(input)?),
        "brightness" => FilterOp::Brightness(amount(input, 1.0)?),
        "contrast" => FilterOp::Contrast(amount(input, 1.0)?),
        "grayscale" => FilterOp::Grayscale(amount(input, 1.0)?.min(1.0)),
        "opacity" => FilterOp::Opacity(amount(input, 1.0)?.min(1.0)),
        "saturate" => FilterOp::Saturate(amount(input, 1.0)?),
        _ => return Err(input.new_custom_error(())),
    };
    Ok(op)
}

/// `<length>?`: a blur's standard deviation, in pixels. Percentages are not a
/// blur radius in CSS, because there is nothing for one to be a percentage of.
fn blur_radius<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ParseError<'i, ()>> {
    if input.is_exhausted() {
        return Ok(0.0);
    }
    match parse_length_percentage(input) {
        Ok(LengthPercentage::Px(px)) if px >= 0.0 => Ok(px),
        Ok(_) | Err(()) => Err(input.new_custom_error(())),
    }
}

/// `<number-percentage>?`: how much of the operation to apply, as the
/// multiplier it stands for. A negative amount is refused rather than clamped,
/// because CSS has no meaning for one.
fn amount<'i, 't>(input: &mut Parser<'i, 't>, omitted: f32) -> Result<f32, ParseError<'i, ()>> {
    if input.is_exhausted() {
        return Ok(omitted);
    }
    let value = if let Ok(percent) = input.try_parse(|i| i.expect_percentage()) {
        percent
    } else {
        parse_number(input).map_err(|()| input.new_custom_error(()))?
    };
    if value < 0.0 {
        return Err(input.new_custom_error(()));
    }
    Ok(value)
}
