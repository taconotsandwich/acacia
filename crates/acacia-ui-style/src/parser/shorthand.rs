use super::*;

pub(super) fn parse_margin_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lpa(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::Margin(t, r, b, l))
}

pub(super) fn parse_padding_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::Padding(t, r, b, l))
}

pub(super) fn parse_border_width_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderWidth(t, r, b, l))
}

pub(super) fn parse_border_radius_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderRadius(t, r, b, l))
}

pub(super) fn parse_border_color_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_color) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderColor(t, r, b, l))
}

// ---------------------------------------------------------------------------
// border-image (nine-slice)
// ---------------------------------------------------------------------------

pub(super) fn parse_border_image_slice_value<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BorderImageSliceValue, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(BorderImageSliceValue::Percent(pct * 100.0));
    }
    let n = input.expect_number().map_err(|_| ())?;
    Ok(BorderImageSliceValue::Number(n))
}

pub(super) fn sides_from_four<T>((t, r, b, l): (T, T, T, T)) -> Sides<T> {
    Sides {
        top: t,
        right: r,
        bottom: b,
        left: l,
    }
}

/// `border-image-slice`: 1-4 numbers/percentages plus an optional `fill` keyword
/// (which may appear before or after the values).
pub(super) fn parse_border_image_slice<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(Sides<BorderImageSliceValue>, bool), ()> {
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

pub(super) fn parse_border_image_width_value<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BorderImageWidthValue, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(BorderImageWidthValue::Auto);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(BorderImageWidthValue::Px(value)),
        Token::Number { value, .. } => Ok(BorderImageWidthValue::Number(value)),
        _ => Err(()),
    }
}

/// `border-image-width`: 1-4 of `<length-px> | <number> | auto`. Percentages are
/// not honored in v1.
pub(super) fn parse_border_image_width<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Sides<BorderImageWidthValue>, ()> {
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

/// `border-image-repeat`: accepted for authoring compatibility (1-2 keywords),
/// but only stretch is honored, so nothing is stored.
pub(super) fn parse_border_image_repeat<'i, 't>(input: &mut Parser<'i, 't>) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..2 {
        let parsed = input.try_parse(|i| {
            let ident = i.expect_ident().map_err(|_| ())?;
            match ident.as_ref() {
                "stretch" | "repeat" | "round" | "space" => Ok(()),
                _ => Err(()),
            }
        });
        if parsed.is_ok() {
            count += 1;
        } else {
            break;
        }
    }
    if count == 0 {
        Err(())
    } else {
        Ok(())
    }
}

/// `border-image-outset`: parsed and ignored (v1 has no outset).
pub(super) fn parse_border_image_outset_ignore<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..4 {
        let ok = input
            .try_parse(|i| {
                let t = i.next().map_err(|_| ())?;
                match *t {
                    Token::Dimension { ref unit, .. } if unit.eq_ignore_ascii_case("px") => Ok(()),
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
    if count == 0 {
        Err(())
    } else {
        Ok(())
    }
}

/// The slice component of the `border-image` shorthand, plus an optional
/// `/ <width> [/ <outset>]` tail. The outset is parsed and discarded.
#[allow(clippy::type_complexity)]
pub(super) fn parse_border_image_slice_group<'i, 't>(
    input: &mut Parser<'i, 't>,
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
/// <repeat>`, components in any order. Unspecified sub-properties reset to their
/// initial values, per CSS shorthand semantics.
pub(super) fn parse_border_image_shorthand<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BorderImage, ()> {
    let mut source: Option<String> = None;
    let mut slice: Option<(Sides<BorderImageSliceValue>, bool)> = None;
    let mut width: Option<Sides<BorderImageWidthValue>> = None;
    let mut saw_repeat = false;

    let mut progressed = true;
    while progressed {
        progressed = false;
        if source.is_none() {
            if let Ok(s) = input.try_parse(parse_background_image) {
                source = Some(s);
                progressed = true;
                continue;
            }
        }
        if slice.is_none() {
            if let Ok((s, w)) = input.try_parse(parse_border_image_slice_group) {
                slice = Some(s);
                if w.is_some() {
                    width = w;
                }
                progressed = true;
                continue;
            }
        }
        if !saw_repeat && input.try_parse(parse_border_image_repeat).is_ok() {
            saw_repeat = true;
            progressed = true;
        }
    }

    if source.is_none() && slice.is_none() && width.is_none() && !saw_repeat {
        return Err(());
    }

    let mut bi = BorderImage::default();
    if let Some(s) = source {
        bi.source = s;
    }
    if let Some((sl, fill)) = slice {
        bi.slice = sl;
        bi.fill = fill;
    }
    if let Some(w) = width {
        bi.width = w;
    }
    Ok(bi)
}

/// Expand 1-4 values to (top, right, bottom, left) per CSS shorthand rules.
pub(super) fn expand_four<T: Copy>(values: Vec<T>) -> Result<(T, T, T, T), ()> {
    match values.len() {
        1 => Ok((values[0], values[0], values[0], values[0])),
        2 => Ok((values[0], values[1], values[0], values[1])),
        3 => Ok((values[0], values[1], values[2], values[1])),
        4 => Ok((values[0], values[1], values[2], values[3])),
        _ => Err(()),
    }
}

pub(super) fn parse_shorthand_lpa<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<LengthPercentageAuto>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage_auto) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        Err(())
    } else {
        Ok(values)
    }
}

pub(super) fn parse_shorthand_lp<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<LengthPercentage>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        Err(())
    } else {
        Ok(values)
    }
}
