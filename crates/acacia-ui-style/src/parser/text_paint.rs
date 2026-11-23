//! The grammars of the text paint and fitting longhands.
//!
//! They draw on the glyphs a text already has -- a stroke along each outline --
//! or choose the size it is shaped at, so none of them is a box property and
//! none of them has a CSS spelling older than the engine's own.

use cssparser::Parser;

use super::values::{parse_color_or_current, parse_length_percentage};
use crate::property::{ColorOrCurrent, CssProperty, LengthPercentage};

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
