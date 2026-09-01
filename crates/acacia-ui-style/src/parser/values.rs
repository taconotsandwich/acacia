use super::*;

pub(super) fn parse_number<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    input.expect_number().map_err(|_| ())
}

pub(super) fn parse_length_percentage_auto<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) => Ok(LengthPercentageAuto::Percent(v)),
    }
}

pub(super) fn parse_length_percentage<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<LengthPercentage, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(LengthPercentage::Percent(pct * 100.0));
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(LengthPercentage::Px(value)),
        Token::Number { value: 0.0, .. } => Ok(LengthPercentage::Px(0.0)),
        _ => Err(()),
    }
}

pub(super) fn parse_display<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Display, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex" => Ok(Display::Flex),
        "grid" => Ok(Display::Grid),
        "block" => Ok(Display::Block),
        "none" => Ok(Display::None),
        _ => Err(()),
    }
}

pub(super) fn parse_flex_direction<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<FlexDirection, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "row" => Ok(FlexDirection::Row),
        "column" => Ok(FlexDirection::Column),
        "row-reverse" => Ok(FlexDirection::RowReverse),
        "column-reverse" => Ok(FlexDirection::ColumnReverse),
        _ => Err(()),
    }
}

pub(super) fn parse_justify_content<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<JustifyContent, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex-start" => Ok(JustifyContent::FlexStart),
        "flex-end" => Ok(JustifyContent::FlexEnd),
        "center" => Ok(JustifyContent::Center),
        "space-between" => Ok(JustifyContent::SpaceBetween),
        "space-around" => Ok(JustifyContent::SpaceAround),
        "space-evenly" => Ok(JustifyContent::SpaceEvenly),
        _ => Err(()),
    }
}

pub(super) fn parse_align_items<'i, 't>(input: &mut Parser<'i, 't>) -> Result<AlignItems, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex-start" => Ok(AlignItems::FlexStart),
        "flex-end" => Ok(AlignItems::FlexEnd),
        "center" => Ok(AlignItems::Center),
        "stretch" => Ok(AlignItems::Stretch),
        "baseline" => Ok(AlignItems::Baseline),
        _ => Err(()),
    }
}

pub(super) fn parse_align_self<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Option<AlignItems>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    parse_align_items(input).map(Some)
}

pub(super) fn parse_nonnegative_number<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let value = parse_number(input)?;
    (value >= 0.0).then_some(value).ok_or(())
}

/// The `flex` shorthand's components: `(grow, shrink, basis)`. The caller
/// expands them into the three longhands; `flex` itself never survives
/// parsing.
pub(super) fn parse_flex_components<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(f32, f32, LengthPercentageAuto), ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok((0.0, 0.0, LengthPercentageAuto::Auto));
    }
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok((1.0, 1.0, LengthPercentageAuto::Auto));
    }
    if input
        .try_parse(|i| i.expect_ident_matching("initial"))
        .is_ok()
    {
        return Ok((0.0, 1.0, LengthPercentageAuto::Auto));
    }

    if let Ok(grow) = input.try_parse(parse_nonnegative_number) {
        if input.is_exhausted() {
            return Ok((grow, 1.0, LengthPercentageAuto::Percent(0.0)));
        }
        if let Ok(shrink) = input.try_parse(parse_nonnegative_number) {
            let basis = if input.is_exhausted() {
                LengthPercentageAuto::Percent(0.0)
            } else {
                parse_length_percentage_auto(input)?
            };
            return Ok((grow, shrink, basis));
        }
        let basis = parse_length_percentage_auto(input)?;
        return Ok((grow, 1.0, basis));
    }

    let basis = parse_length_percentage_auto(input)?;
    Ok((1.0, 1.0, basis))
}

pub(super) fn parse_line_height<'i, 't>(input: &mut Parser<'i, 't>) -> Result<LineHeight, ()> {
    if input
        .try_parse(|i| i.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(LineHeight::Normal);
    }
    if let Ok(value) = input.try_parse(parse_nonnegative_number) {
        return Ok(LineHeight::Number(value));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(LineHeight::Px(value)),
        LengthPercentage::Percent(value) if value >= 0.0 => Ok(LineHeight::Percent(value)),
        _ => Err(()),
    }
}

pub(super) fn parse_z_index<'i, 't>(input: &mut Parser<'i, 't>) -> Result<ZIndex, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ZIndex::Auto);
    }
    input.expect_integer().map(ZIndex::Integer).map_err(|_| ())
}

pub(super) fn parse_flex_wrap<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FlexWrap, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "nowrap" => Ok(FlexWrap::NoWrap),
        "wrap" => Ok(FlexWrap::Wrap),
        "wrap-reverse" => Ok(FlexWrap::WrapReverse),
        _ => Err(()),
    }
}

pub(super) fn parse_text_align<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TextAlign, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "left" => Ok(TextAlign::Left),
        "center" => Ok(TextAlign::Center),
        "right" => Ok(TextAlign::Right),
        "justify" => Ok(TextAlign::Justify),
        _ => Err(()),
    }
}

pub(super) fn parse_overflow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Overflow, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "visible" => Ok(Overflow::Visible),
        "hidden" => Ok(Overflow::Hidden),
        "scroll" => Ok(Overflow::Scroll),
        _ => Err(()),
    }
}

pub(super) fn parse_pointer_events<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<PointerEvents, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "auto" => Ok(PointerEvents::Auto),
        "none" => Ok(PointerEvents::None),
        _ => Err(()),
    }
}

pub(super) fn parse_visibility<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Visibility, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "visible" => Ok(Visibility::Visible),
        "hidden" => Ok(Visibility::Hidden),
        _ => Err(()),
    }
}

pub(super) fn parse_cursor<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Cursor, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "default" => Ok(Cursor::Default),
        "pointer" => Ok(Cursor::Pointer),
        "text" => Ok(Cursor::Text),
        "grab" => Ok(Cursor::Grab),
        "grabbing" => Ok(Cursor::Grabbing),
        "not-allowed" => Ok(Cursor::NotAllowed),
        "none" => Ok(Cursor::CursorNone),
        _ => Err(()),
    }
}

pub(super) fn parse_position<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Position, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "static" => Ok(Position::Static),
        "relative" => Ok(Position::Relative),
        "absolute" => Ok(Position::Absolute),
        _ => Err(()),
    }
}

pub(super) fn parse_color<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Color, ()> {
    let token = input.next().map_err(|_| ())?;
    match token {
        Token::Hash(ref value) | Token::IDHash(ref value) => {
            let (r, g, b, a) =
                cssparser::color::parse_hash_color(value.as_bytes()).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a,
            })
        }
        Token::Ident(ref name) => {
            if name.eq_ignore_ascii_case("transparent") {
                return Ok(Color::TRANSPARENT);
            }
            let (r, g, b) = cssparser::color::parse_named_color(name).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            })
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("rgb") || name.eq_ignore_ascii_case("rgba") =>
        {
            input
                .parse_nested_block(|input| {
                    let r = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let g = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let b = input.expect_number()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        input.expect_number().unwrap_or(1.0)
                    } else {
                        1.0
                    };
                    Ok(Color {
                        r: r / 255.0,
                        g: g / 255.0,
                        b: b / 255.0,
                        a,
                    })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla") =>
        {
            input
                .parse_nested_block(|input| {
                    let h = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let s = input.expect_percentage()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let l = input.expect_percentage()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        input.expect_number().unwrap_or(1.0)
                    } else {
                        1.0
                    };
                    let (r, g, b) = hsl_to_rgb(h, s, l);
                    Ok(Color { r, g, b, a })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        _ => Err(()),
    }
}

/// Convert HSL to RGB.
///
/// * `h` - hue in degrees (0-360)
/// * `s` - saturation as a unit value (0.0-1.0, from `expect_percentage`)
/// * `l` - lightness as a unit value (0.0-1.0, from `expect_percentage`)
///
/// Returns (r, g, b) each in 0.0-1.0.
pub(super) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    (r1 + m, g1 + m, b1 + m)
}

pub(super) fn parse_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    let mut families = Vec::new();

    loop {
        families.push(parse_single_font_family(input)?);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }

    if families.is_empty() {
        Err(())
    } else {
        Ok(families.join(","))
    }
}

pub(super) fn parse_single_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    if let Ok(s) = input.try_parse(|i| i.expect_string_cloned()) {
        return Ok(s.as_ref().to_owned());
    }

    let first = input.expect_ident_cloned().map_err(|_| ())?;
    let mut parts = vec![first.as_ref().to_owned()];
    while let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        parts.push(ident.as_ref().to_owned());
    }
    Ok(parts.join(" "))
}

pub(super) fn parse_font_weight<'i, 't>(input: &mut Parser<'i, 't>) -> Result<u16, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.as_ref() {
            "normal" => Ok(400),
            "bold" => Ok(700),
            _ => Err(()),
        };
    }
    let n = input.expect_number().map_err(|_| ())?;
    if !(1.0..=1000.0).contains(&n) {
        return Err(());
    }
    Ok(n as u16)
}
