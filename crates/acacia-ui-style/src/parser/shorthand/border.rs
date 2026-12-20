use super::super::*;
use super::{expand_four, parse_shorthand_lp, sides_from_four};

pub(super) fn expand_border_width<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_line_width) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::BorderTopWidth(t),
        CssProperty::BorderRightWidth(r),
        CssProperty::BorderBottomWidth(b),
        CssProperty::BorderLeftWidth(l),
    ])
}

pub(super) fn expand_border_style<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_style) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::BorderTopStyle(t),
        CssProperty::BorderRightStyle(r),
        CssProperty::BorderBottomStyle(b),
        CssProperty::BorderLeftStyle(l),
    ])
}

pub(super) fn expand_border_color<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_color_or_current) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::BorderTopColor(t),
        CssProperty::BorderRightColor(r),
        CssProperty::BorderBottomColor(b),
        CssProperty::BorderLeftColor(l),
    ])
}

fn parse_border_line<'i>(input: &mut Parser<'i>) -> Result<(LengthPercentage, BorderStyle, ColorOrCurrent), ()> {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    while !input.is_exhausted() {
        if style.is_none()
            && let Ok(v) = input.try_parse(parse_border_style)
        {
            style = Some(v);
            continue;
        }
        if width.is_none()
            && let Ok(v) = input.try_parse(parse_line_width)
        {
            width = Some(v);
            continue;
        }
        if color.is_none()
            && let Ok(v) = input.try_parse(parse_color_or_current)
        {
            color = Some(v);
            continue;
        }
        return Err(());
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(());
    }
    // An omitted `<line-width>` resets to `medium` (3px); the cascade zeroes
    // computed border widths whose style is `none` or `hidden`.
    Ok((
        width.unwrap_or(LengthPercentage::Px(3.0)),
        style.unwrap_or(BorderStyle::None),
        color.unwrap_or(ColorOrCurrent::CurrentColor),
    ))
}

pub(super) fn expand_border<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (width, style, color) = parse_border_line(input)?;
    Ok(vec![
        CssProperty::BorderTopWidth(width),
        CssProperty::BorderRightWidth(width),
        CssProperty::BorderBottomWidth(width),
        CssProperty::BorderLeftWidth(width),
        CssProperty::BorderTopStyle(style),
        CssProperty::BorderRightStyle(style),
        CssProperty::BorderBottomStyle(style),
        CssProperty::BorderLeftStyle(style),
        CssProperty::BorderTopColor(color),
        CssProperty::BorderRightColor(color),
        CssProperty::BorderBottomColor(color),
        CssProperty::BorderLeftColor(color),
    ])
}

pub(super) fn expand_border_side<'i>(
    input: &mut Parser<'i>,
    wrap_w: fn(LengthPercentage) -> CssProperty,
    wrap_s: fn(BorderStyle) -> CssProperty,
    wrap_c: fn(ColorOrCurrent) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    let (width, style, color) = parse_border_line(input)?;
    Ok(vec![wrap_w(width), wrap_s(style), wrap_c(color)])
}

pub(super) fn expand_border_axis<'i>(
    input: &mut Parser<'i>,
    wrap_start_w: fn(LengthPercentage) -> CssProperty,
    wrap_end_w: fn(LengthPercentage) -> CssProperty,
    wrap_start_s: fn(BorderStyle) -> CssProperty,
    wrap_end_s: fn(BorderStyle) -> CssProperty,
    wrap_start_c: fn(ColorOrCurrent) -> CssProperty,
    wrap_end_c: fn(ColorOrCurrent) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    let (width, style, color) = parse_border_line(input)?;
    Ok(vec![
        wrap_start_w(width),
        wrap_end_w(width),
        wrap_start_s(style),
        wrap_end_s(style),
        wrap_start_c(color),
        wrap_end_c(color),
    ])
}

pub(super) fn expand_border_axis_width<'i>(
    input: &mut Parser<'i>,
    wrap_start: fn(LengthPercentage) -> CssProperty,
    wrap_end: fn(LengthPercentage) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    let start = parse_line_width(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_line_width(input)?
    };
    Ok(vec![wrap_start(start), wrap_end(end)])
}

pub(super) fn expand_border_axis_style<'i>(
    input: &mut Parser<'i>,
    wrap_start: fn(BorderStyle) -> CssProperty,
    wrap_end: fn(BorderStyle) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    let start = parse_border_style(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_border_style(input)?
    };
    Ok(vec![wrap_start(start), wrap_end(end)])
}

pub(super) fn expand_border_axis_color<'i>(
    input: &mut Parser<'i>,
    wrap_start: fn(ColorOrCurrent) -> CssProperty,
    wrap_end: fn(ColorOrCurrent) -> CssProperty,
) -> Result<Vec<CssProperty>, ()> {
    let start = parse_color_or_current(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_color_or_current(input)?
    };
    Ok(vec![wrap_start(start), wrap_end(end)])
}

fn parse_nonnegative_radii<'i>(input: &mut Parser<'i>) -> Result<[LengthPercentage; 4], ()> {
    let values = parse_shorthand_lp(input)?;
    for value in &values {
        if matches!(value, LengthPercentage::Px(v) | LengthPercentage::Percent(v) if *v < 0.0) {
            return Err(());
        }
    }
    let (tl, tr, br, bl) = expand_four(values)?;
    Ok([tl, tr, br, bl])
}

pub(super) fn expand_border_radius<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let x = parse_nonnegative_radii(input)?;
    let y = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_nonnegative_radii(input)?
    } else {
        x
    };
    Ok(vec![
        CssProperty::BorderTopLeftRadius(CornerRadius::elliptical(x[0], y[0])),
        CssProperty::BorderTopRightRadius(CornerRadius::elliptical(x[1], y[1])),
        CssProperty::BorderBottomRightRadius(CornerRadius::elliptical(x[2], y[2])),
        CssProperty::BorderBottomLeftRadius(CornerRadius::elliptical(x[3], y[3])),
    ])
}

pub(crate) fn parse_border_image_slice_value<'i>(input: &mut Parser<'i>) -> Result<BorderImageSliceValue, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(BorderImageSliceValue::Percent(pct * 100.0));
    }
    let n = input.expect_number().map_err(|_| ())?;
    Ok(BorderImageSliceValue::Number(n))
}

/// `border-image-slice`: 1-4 numbers/percentages plus an optional `fill` keyword
/// (which may appear before or after the values).
pub(crate) fn parse_border_image_slice<'i>(input: &mut Parser<'i>) -> Result<(Sides<BorderImageSliceValue>, bool), ()> {
    let mut fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_slice_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if !fill {
        fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    }
    if values.is_empty() {
        return Err(());
    }
    Ok((sides_from_four(expand_four(values)?), fill))
}

pub(crate) fn parse_border_image_width_value<'i>(input: &mut Parser<'i>) -> Result<BorderImageWidthValue, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(BorderImageWidthValue::Auto);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => crate::dimension::in_absolute_length_unit(value, unit)
            .map(BorderImageWidthValue::Px)
            .ok_or(()),
        Token::Number { value, .. } => Ok(BorderImageWidthValue::Number(value)),
        _ => Err(()),
    }
}

/// `border-image-width`: 1-4 of `<length-px> | <number> | auto`. Percentages are
/// not honored in v1.
pub(crate) fn parse_border_image_width<'i>(input: &mut Parser<'i>) -> Result<Sides<BorderImageWidthValue>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_width_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    Ok(sides_from_four(expand_four(values)?))
}

/// The shorthand's `border-image-repeat` component is the longhand's own
/// grammar, so the keywords it accepts are written down once.
fn parse_border_image_repeat<'i>(input: &mut Parser<'i>) -> Result<CssProperty, ()> {
    crate::property::registry::descriptor_by_name("border-image-repeat")
        .expect("border-image-repeat is a longhand")
        .parse(input)
        .map_err(|_| ())
}

/// `border-image-outset` is parsed and ignored because it has no stored value.
pub(crate) fn parse_border_image_outset_ignore<'i>(input: &mut Parser<'i>) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..4 {
        let ok = input
            .try_parse(|i| {
                let t = i.next().map_err(|_| ())?;
                match *t {
                    Token::Dimension { value, ref unit, .. }
                        if crate::dimension::in_absolute_length_unit(value, unit).is_some() =>
                    {
                        Ok(())
                    }
                    Token::Number { .. } => Ok(()),
                    _ => Err(()),
                }
            })
            .is_ok();
        if ok {
            count += 1;
        } else {
            break;
        }
    }
    if count == 0 { Err(()) } else { Ok(()) }
}

/// The slice component of the `border-image` shorthand, plus an optional
/// `/ <width> [/ <outset>]` tail. The outset is parsed and discarded.
#[allow(clippy::type_complexity)]
pub(crate) fn parse_border_image_slice_group<'i>(
    input: &mut Parser<'i>,
) -> Result<
    (
        (Sides<BorderImageSliceValue>, bool),
        Option<Sides<BorderImageWidthValue>>,
    ),
    (),
> {
    let slice = parse_border_image_slice(input)?;
    let mut width = None;
    if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        width = input.try_parse(parse_border_image_width).ok();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            let _ = input.try_parse(parse_border_image_outset_ignore);
        }
    }
    Ok((slice, width))
}

/// `border-image` shorthand: `<source> || <slice> [ / <width> [ / <outset> ] ] ||
/// <repeat>`, components in any order.
pub(super) fn expand_border_image<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut source: Option<String> = None;
    let mut slice: Option<(Sides<BorderImageSliceValue>, bool)> = None;
    let mut width: Option<Sides<BorderImageWidthValue>> = None;
    let mut saw_repeat = false;

    let mut progressed = true;
    while progressed {
        progressed = false;
        if source.is_none()
            && let Ok(s) = input.try_parse(parse_image_url)
        {
            source = Some(s);
            progressed = true;
            continue;
        }
        if slice.is_none()
            && let Ok((s, w)) = input.try_parse(parse_border_image_slice_group)
        {
            slice = Some(s);
            if w.is_some() {
                width = w;
            }
            progressed = true;
            continue;
        }
        if !saw_repeat && input.try_parse(parse_border_image_repeat).is_ok() {
            saw_repeat = true;
            progressed = true;
        }
    }

    if source.is_none() && slice.is_none() && width.is_none() && !saw_repeat {
        return Err(());
    }

    let initial = BorderImage::default();
    let (slice_sides, fill) = slice.unwrap_or((initial.slice, initial.fill));
    Ok(vec![
        CssProperty::BorderImageSource(source.unwrap_or(initial.source)),
        CssProperty::BorderImageSlice((slice_sides, fill)),
        CssProperty::BorderImageWidth(width.unwrap_or(initial.width)),
        CssProperty::BorderImageRepeat(BorderImageRepeat::Stretch),
    ])
}

/// `outline: <'outline-width'> || <'outline-style'> || <'outline-color'>`.
pub(super) fn expand_outline<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut width = None;
    let mut style = None;
    let mut color = None;
    while !input.is_exhausted() {
        if style.is_none()
            && let Ok(value) = input.try_parse(parse_outline_style)
        {
            style = Some(value);
            continue;
        }
        if width.is_none()
            && let Ok(value) = input.try_parse(parse_outline_width)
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
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(());
    }
    // An omitted `outline-width` resets to `medium` (3px); the cascade zeroes
    // computed `outline-width` when `outline-style` is `none`.
    Ok(vec![
        CssProperty::OutlineWidth(width.unwrap_or(3.0)),
        CssProperty::OutlineColor(color.unwrap_or_default()),
        CssProperty::OutlineStyle(style.unwrap_or_default()),
    ])
}
