//! The grammars of the text paint and fitting longhands.
//!
//! They draw on the glyphs a text already has -- a stroke along each outline,
//! a shadow behind them -- or choose the size it is shaped at, so none of them
//! is a box property.

use cssparser::Parser;

use super::advanced::{parse_nonnegative_px_value, parse_px_value};
use super::color::parse_color_or_current;
use super::values::parse_length_percentage;
use crate::property::{ColorOrCurrent, CssProperty, LengthPercentage, TextFit, TextFitMethod, TextShadow};

/// `-webkit-text-stroke-width`: `<length [0,inf]>` in pixels.
///
/// A percentage has nothing to resolve against: a stroke is drawn along a
/// glyph's outline, not across a box.
pub(crate) fn parse_text_stroke_width<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(px),
        _ => Err(()),
    }
}

/// `-webkit-text-stroke: <'-webkit-text-stroke-width'> || <'-webkit-text-stroke-color'>`,
/// in either order, each written at most once.
///
/// A longhand the declaration leaves out is reset to its initial value, so
/// `-webkit-text-stroke: red` names a colour for a stroke that is not drawn,
/// exactly as `outline: red` does.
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

/// `text-shadow: none | [ <color>? && <length>{2} <length [0,∞]>? ]`, in pixels
/// (CSS Text Decoration 3 § 4).
///
/// One shadow: the third length is a blur radius, which may not be negative
/// (with `calc()` clamped to 0 per CSS Values 4 § 10.12), and a comma would
/// start a second shadow, which the grammar does not take. A shadow with no
/// blur is hard, and one with no colour defaults to `currentcolor`.
pub(crate) fn parse_text_shadow<'i>(input: &mut Parser<'i>) -> Result<TextShadow, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TextShadow::None);
    }
    let mut color = None;
    let mut lengths = None;
    loop {
        if lengths.is_none()
            && let Ok(parsed) = input.try_parse(parse_text_shadow_lengths)
        {
            lengths = Some(parsed);
            continue;
        }
        if color.is_none()
            && let Ok(parsed) = input.try_parse(parse_color_or_current)
        {
            color = Some(parsed);
            continue;
        }
        break;
    }
    let (x, y, blur) = lengths.ok_or(())?;
    Ok(TextShadow::Offset {
        x,
        y,
        blur,
        color: color.unwrap_or(ColorOrCurrent::CurrentColor),
    })
}

fn parse_text_shadow_lengths<'i>(input: &mut Parser<'i>) -> Result<(f32, f32, f32), ()> {
    let x = parse_px_value(input)?;
    let y = parse_px_value(input)?;
    let blur = if let Ok(blur) = input.try_parse(parse_nonnegative_px_value) {
        blur
    } else if input.try_parse(parse_px_value).is_ok() {
        return Err(());
    } else {
        0.0
    };
    if input.try_parse(parse_px_value).is_ok() {
        return Err(());
    }
    Ok((x, y, blur))
}

/// `text-fit: none | [grow | shrink] [consistent]? <percentage>?`.
///
/// `per-line` is rejected as a parse error.
pub(crate) fn parse_text_fit<'i>(input: &mut Parser<'i>) -> Result<TextFit, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TextFit::None);
    }
    let method = {
        let ident = input.expect_ident().map_err(|_| ())?;
        if ident.eq_ignore_ascii_case("grow") {
            TextFitMethod::Grow
        } else if ident.eq_ignore_ascii_case("shrink") {
            TextFitMethod::Shrink
        } else {
            return Err(());
        }
    };
    let consistent = input.try_parse(|i| i.expect_ident_matching("consistent")).is_ok();
    let limit_percent = input
        .try_parse(|i| {
            let pct = i.expect_percentage().map_err(|_| ())?;
            if pct.is_finite() && pct >= 0.0 {
                Ok(pct * 100.0)
            } else {
                Err(())
            }
        })
        .ok();
    Ok(TextFit::Fit {
        method,
        consistent,
        limit_percent,
    })
}
