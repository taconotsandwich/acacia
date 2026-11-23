//! The grammars of the text paint and fitting longhands.
//!
//! They draw on the glyphs a text already has -- a stroke along each outline,
//! a shadow behind them -- or choose the size it is shaped at, so none of them
//! is a box property.

use cssparser::Parser;

use super::advanced::parse_px_value;
use super::values::{parse_color, parse_color_or_current, parse_length_percentage};
use crate::property::{
    Color, ColorOrCurrent, CssProperty, FontSizeFit, LengthPercentage, TextShadow,
};

/// `text-stroke-width`: `<length [0,inf]>` in pixels.
///
/// A percentage has nothing to resolve against: a stroke is drawn along a
/// glyph's outline, not across a box.
pub(crate) fn parse_text_stroke_width<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(px),
        _ => Err(()),
    }
}

/// `text-stroke: <'text-stroke-width'> || <'text-stroke-color'>`, in either
/// order, each written at most once.
///
/// A longhand the declaration leaves out is reset to its initial value, so
/// `text-stroke: red` names a colour for a stroke that is not drawn, exactly as
/// `outline: red` does.
pub(crate) fn expand_text_stroke<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut width = None;
    let mut color = None;
    while !input.is_exhausted() {
        if width.is_none()
            && let Ok(value) = input.try_parse(parse_text_stroke_width)
        {
            width = Some(value);
            continue;
        }
        if color.is_none()
            && let Ok(value) = input.try_parse(parse_color_or_current)
        {
            color = Some(value);
            continue;
        }
        return Err(());
    }
    if width.is_none() && color.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::TextStrokeWidth(width.unwrap_or_default()),
        CssProperty::TextStrokeColor(color.unwrap_or(ColorOrCurrent::CurrentColor)),
    ])
}

/// `text-shadow: none | <color>? <length> <length> <color>?`, in pixels.
///
/// One hard shadow: a third length would be a blur radius, which this grammar
/// does not take, and a comma would start a second shadow, which it does not
/// take either. A shadow with no colour is black, as a `box-shadow` is.
pub(crate) fn parse_text_shadow<'i>(input: &mut Parser<'i>) -> Result<TextShadow, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TextShadow::None);
    }
    let leading = input.try_parse(parse_color).ok();
    let x = parse_px_value(input)?;
    let y = parse_px_value(input)?;
    let color = match leading {
        Some(color) => color,
        None => input.try_parse(parse_color).unwrap_or(Color::BLACK),
    };
    Ok(TextShadow::Offset { x, y, color })
}

/// `font-size-fit: none | <length [>0]> <length [>0]>`, in pixels, the
/// smaller first.
///
/// A percentage would have to resolve against the size the text is being
/// fitted for, so the range takes lengths only.
pub(crate) fn parse_font_size_fit<'i>(input: &mut Parser<'i>) -> Result<FontSizeFit, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(FontSizeFit::None);
    }
    let min = parse_px_value(input)?;
    let max = parse_px_value(input)?;
    if min > 0.0 && min <= max && max.is_finite() {
        Ok(FontSizeFit::Range { min, max })
    } else {
        Err(())
    }
}
