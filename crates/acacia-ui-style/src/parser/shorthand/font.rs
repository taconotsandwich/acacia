use super::super::*;

fn is_system_font(ident: &str) -> bool {
    matches!(
        ident.to_ascii_lowercase().as_str(),
        "caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar"
    )
}

/// `font: [ [ style || variant || weight ]? size [ / line-height ]? family ] | <system-font>`.
pub(super) fn expand_font<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    if let Ok(sys) = input.try_parse(|i| {
        let ident = i.expect_ident().map_err(|_| ())?;
        if is_system_font(ident) && i.is_exhausted() {
            Ok(())
        } else {
            Err(())
        }
    }) {
        let () = sys;
        return Ok(vec![
            CssProperty::FontStyle(FontStyle::Normal),
            CssProperty::FontWeight(400),
            CssProperty::FontSize(LengthPercentage::Px(16.0)),
            CssProperty::LineHeight(LineHeight::Normal),
            CssProperty::FontFamily(String::from("sans-serif")),
        ]);
    }

    let mut style: Option<FontStyle> = None;
    let mut weight: Option<u16> = None;
    let mut variant_seen = false;
    let mut normals_seen: u8 = 0;

    while !input.is_exhausted() {
        if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
            normals_seen += 1;
            continue;
        }
        if style.is_none()
            && let Ok(v) = input.try_parse(|i| {
                let s = parse_font_style(i)?;
                if s == FontStyle::Normal { Err(()) } else { Ok(s) }
            })
        {
            style = Some(v);
            continue;
        }
        if !variant_seen && input.try_parse(|i| i.expect_ident_matching("small-caps")).is_ok() {
            variant_seen = true;
            continue;
        }
        if weight.is_none()
            && let Ok(w) = input.try_parse(|i| {
                if i.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
                    return Err(());
                }
                parse_font_weight(i)
            })
        {
            weight = Some(w);
            continue;
        }
        break;
    }

    let slots_used = u8::from(style.is_some()) + u8::from(weight.is_some()) + u8::from(variant_seen) + normals_seen;
    if slots_used > 3 {
        return Err(());
    }

    let size = parse_length_percentage(input)?;
    match size {
        LengthPercentage::Px(v) | LengthPercentage::Percent(v) if v < 0.0 => return Err(()),
        _ => {}
    }

    let line_height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_line_height(input)?
    } else {
        LineHeight::Normal
    };

    let family = parse_font_family(input)?;

    Ok(vec![
        CssProperty::FontStyle(style.unwrap_or(FontStyle::Normal)),
        CssProperty::FontWeight(weight.unwrap_or(400)),
        CssProperty::FontSize(size),
        CssProperty::LineHeight(line_height),
        CssProperty::FontFamily(family),
    ])
}

/// `list-style: <list-style-type> || <list-style-position>`.
pub(super) fn expand_list_style<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut style_type: Option<ListStyleType> = None;
    let mut position: Option<ListStylePosition> = None;
    while !input.is_exhausted() {
        let ident = input.expect_ident().map_err(|_| ())?.to_ascii_lowercase();
        match ident.as_str() {
            "disc" if style_type.is_none() => style_type = Some(ListStyleType::Disc),
            "circle" if style_type.is_none() => style_type = Some(ListStyleType::Circle),
            "square" if style_type.is_none() => style_type = Some(ListStyleType::Square),
            "decimal" if style_type.is_none() => style_type = Some(ListStyleType::Decimal),
            "none" if style_type.is_none() => style_type = Some(ListStyleType::None),
            "disclosure-closed" if style_type.is_none() => style_type = Some(ListStyleType::DisclosureClosed),
            "disclosure-open" if style_type.is_none() => style_type = Some(ListStyleType::DisclosureOpen),
            "outside" if position.is_none() => position = Some(ListStylePosition::Outside),
            "inside" if position.is_none() => position = Some(ListStylePosition::Inside),
            _ => return Err(()),
        }
    }
    if style_type.is_none() && position.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::ListStyleType(style_type.unwrap_or_default()),
        CssProperty::ListStylePosition(position.unwrap_or_default()),
    ])
}
