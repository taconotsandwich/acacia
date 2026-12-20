use super::*;
use crate::calc;

pub(crate) fn parse_number<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    // A math function stands wherever a number does, and carries the dimension
    // it works out to: `calc(1px * 2)` is a length, so it is no number here.
    let math = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Number(number) => Ok(number),
        _ => Err(()),
    });
    if let Ok(number) = math {
        return Ok(number);
    }
    input.expect_number().map_err(|_| ())
}

pub(crate) fn parse_length_percentage_auto<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) => Ok(LengthPercentageAuto::Percent(v)),
        LengthPercentage::Calc(id) => Ok(LengthPercentageAuto::Calc(id)),
    }
}

pub(crate) fn parse_margin<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    if let Ok(math) = input.try_parse(calc::parse_anchor_size_length) {
        return Ok(match math {
            calc::LengthResult::Px(value) => LengthPercentageAuto::Px(value),
            calc::LengthResult::Percent(value) => LengthPercentageAuto::Percent(value),
            calc::LengthResult::Mixed(id) => LengthPercentageAuto::Calc(id),
        });
    }
    parse_length_percentage_auto(input)
}

/// `top`, `right`, `bottom` and `left`: `auto | <length-percentage>`, where
/// `anchor()` or `anchor-size()` may stand for a length (CSS Anchor
/// Positioning 1 §§ 3.2, 3.3).
pub(crate) fn parse_inset<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if let Ok(math) = input.try_parse(calc::parse_anchored_length) {
        return Ok(match math {
            calc::LengthResult::Px(value) => LengthPercentageAuto::Px(value),
            calc::LengthResult::Percent(value) => LengthPercentageAuto::Percent(value),
            calc::LengthResult::Mixed(id) => LengthPercentageAuto::Calc(id),
        });
    }
    parse_length_percentage_auto(input)
}

fn parse_intrinsic_size<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if let Ok(kind) = input.try_parse(|i| -> Result<LengthPercentageAuto, ()> {
        let ident = i.expect_ident().map_err(|_| ())?;
        match ident.to_ascii_lowercase().as_str() {
            "min-content" => Ok(LengthPercentageAuto::MinContent),
            "max-content" => Ok(LengthPercentageAuto::MaxContent),
            "fit-content" => Ok(LengthPercentageAuto::FitContent),
            "stretch" => Ok(LengthPercentageAuto::Stretch),
            _ => Err(()),
        }
    }) {
        return Ok(kind);
    }
    if let Ok(math) = input.try_parse(calc::parse_anchor_size_length) {
        return Ok(match math {
            calc::LengthResult::Px(value) => LengthPercentageAuto::Px(value),
            calc::LengthResult::Percent(value) => LengthPercentageAuto::Percent(value),
            calc::LengthResult::Mixed(id) => LengthPercentageAuto::Calc(id),
        });
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) => Ok(LengthPercentageAuto::Percent(v)),
        LengthPercentage::Calc(id) => Ok(LengthPercentageAuto::Calc(id)),
    }
}

pub(crate) fn parse_sizing_length<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    parse_intrinsic_size(input)
}

pub(crate) fn parse_max_sizing_length<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(LengthPercentageAuto::None);
    }
    parse_intrinsic_size(input)
}

pub(crate) fn parse_flex_basis<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("content")).is_ok() {
        return Ok(LengthPercentageAuto::Content);
    }
    parse_sizing_length(input)
}

pub(crate) fn parse_contain_intrinsic_block_size<'i>(input: &mut Parser<'i>) -> Result<ContainIntrinsicBlockSize, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(ContainIntrinsicBlockSize::None);
    }
    let auto = input.try_parse(|i| i.expect_ident_matching("auto")).is_ok();
    let value = match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value.is_finite() && value >= 0.0 => value,
        _ => return Err(()),
    };
    if auto {
        Ok(ContainIntrinsicBlockSize::AutoLength(value))
    } else {
        Ok(ContainIntrinsicBlockSize::Length(value))
    }
}

pub(crate) fn parse_corner_radius<'i>(input: &mut Parser<'i>) -> Result<CornerRadius, ()> {
    let x = parse_length_percentage(input)?;
    if matches!(x, LengthPercentage::Px(v) | LengthPercentage::Percent(v) if v < 0.0) {
        return Err(());
    }
    let y = if let Ok(second) = input.try_parse(parse_length_percentage) {
        if matches!(second, LengthPercentage::Px(v) | LengthPercentage::Percent(v) if v < 0.0) {
            return Err(());
        }
        second
    } else {
        x
    };
    Ok(CornerRadius::elliptical(x, y))
}

pub(crate) fn parse_length_percentage<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, ()> {
    let math = input.try_parse(|input| -> Result<LengthPercentage, ()> {
        match calc::parse_length(input)? {
            calc::LengthResult::Px(value) => Ok(LengthPercentage::Px(value)),
            calc::LengthResult::Percent(value) => Ok(LengthPercentage::Percent(value)),
            calc::LengthResult::Mixed(id) => Ok(LengthPercentage::Calc(id)),
        }
    });
    if let Ok(value) = math {
        return Ok(value);
    }
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(LengthPercentage::Percent(pct * 100.0));
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => crate::dimension::in_absolute_length_unit(value, unit)
            .map(LengthPercentage::Px)
            .ok_or(()),
        Token::Number { value: 0.0, .. } => Ok(LengthPercentage::Px(0.0)),
        _ => Err(()),
    }
}

/// `row-gap` and `column-gap`: `normal | <length-percentage [0,inf]>`.
///
/// `normal` is zero for both layout modes this engine has: CSS only gives it a
/// nonzero meaning in multi-column layout, which does not exist here. Storing
/// it as zero keeps one computed value per axis, so the layout mapping never
/// re-decides what the keyword meant.
pub(crate) fn parse_gap<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, ()> {
    if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
        return Ok(LengthPercentage::Px(0.0));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(LengthPercentage::Px(value)),
        LengthPercentage::Percent(value) if value >= 0.0 => Ok(LengthPercentage::Percent(value)),
        LengthPercentage::Calc(id) => Ok(LengthPercentage::Calc(id)),
        _ => Err(()),
    }
}

/// `aspect-ratio`: `auto | <ratio>`, where `<ratio>` is `<number> [ / <number> ]?`.
///
/// The ratio is reduced to the single width-to-height number layout needs, so
/// `16 / 9` and `1.7778` are the same computed value and nothing downstream
/// divides again. Only a finite, positive ratio is a ratio: a zero or negative
/// number, or a division by zero, is degenerate and refused rather than stored
/// as a value that would make a box collapse.
///
/// CSS also allows `auto && <ratio>` for replaced elements, which layout here
/// cannot express: it is one optional ratio per box, so that form is refused
/// instead of being accepted and half-applied.
pub(crate) fn parse_aspect_ratio<'i>(input: &mut Parser<'i>) -> Result<Option<f32>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    let width = parse_number(input)?;
    let height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_number(input)?
    } else {
        1.0
    };
    let ratio = width / height;
    (ratio.is_finite() && ratio > 0.0).then_some(Some(ratio)).ok_or(())
}

pub(crate) fn parse_nonnegative_number<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let value = parse_number(input)?;
    (value >= 0.0).then_some(value).ok_or(())
}

/// The `flex` shorthand's components: `(grow, shrink, basis)`. The caller
/// expands them into the three longhands; `flex` itself never survives
/// parsing.
pub(crate) fn parse_flex_components<'i>(input: &mut Parser<'i>) -> Result<(f32, f32, LengthPercentageAuto), ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok((0.0, 0.0, LengthPercentageAuto::Auto));
    }
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok((1.0, 1.0, LengthPercentageAuto::Auto));
    }
    if input.try_parse(|i| i.expect_ident_matching("initial")).is_ok() {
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
                parse_flex_basis(input)?
            };
            return Ok((grow, shrink, basis));
        }
        let basis = parse_flex_basis(input)?;
        return Ok((grow, 1.0, basis));
    }

    let basis = parse_flex_basis(input)?;
    Ok((1.0, 1.0, basis))
}

pub(crate) fn parse_line_height<'i>(input: &mut Parser<'i>) -> Result<LineHeight, ()> {
    if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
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

pub(crate) fn parse_text_spacing<'i>(input: &mut Parser<'i>) -> Result<TextSpacing, ()> {
    if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
        return Ok(TextSpacing::Normal);
    }
    // Neither spacing property has a percentage form: there is no box dimension
    // for one to resolve against.
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) => Ok(TextSpacing::Px(value)),
        LengthPercentage::Percent(_) | LengthPercentage::Calc(_) => Err(()),
    }
}

pub(crate) fn parse_integer<'i>(input: &mut Parser<'i>) -> Result<i32, ()> {
    input.expect_integer().map_err(|_| ())
}

/// One axis of `overflow`. Both longhands and the shorthand parse through
/// here, so the axes accept exactly the same keywords.
pub(crate) fn parse_overflow<'i>(input: &mut Parser<'i>) -> Result<Overflow, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "visible" => Ok(Overflow::Visible),
        "hidden" => Ok(Overflow::Hidden),
        "clip" => Ok(Overflow::Clip),
        "scroll" => Ok(Overflow::Scroll),
        "auto" => Ok(Overflow::Auto),
        _ => Err(()),
    }
}

/// One axis of `overscroll-behavior`. Both longhands and the shorthand parse
/// through here, so the axes accept exactly the same keywords.
pub(crate) fn parse_overscroll<'i>(input: &mut Parser<'i>) -> Result<Overscroll, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "auto" => Ok(Overscroll::Auto),
        "contain" => Ok(Overscroll::Contain),
        "none" => Ok(Overscroll::None),
        _ => Err(()),
    }
}

/// `container-name: none | <custom-ident>`.
///
/// The name is kept with the letters the author wrote, because a `@container`
/// rule calls a box by the name it was given. The words a query is itself
/// written with cannot be names, or a rule could not tell the two apart.
pub(crate) fn parse_container_name<'i>(input: &mut Parser<'i>) -> Result<Option<String>, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if crate::media::container::is_reserved_container_name(ident) {
        return Err(());
    }
    Ok(Some(ident.as_ref().to_owned()))
}

pub(crate) fn parse_z_index<'i>(input: &mut Parser<'i>) -> Result<ZIndex, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ZIndex::Auto);
    }
    input.expect_integer().map(ZIndex::Integer).map_err(|_| ())
}

pub(crate) fn parse_font_family<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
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

pub(crate) fn parse_single_font_family<'i>(input: &mut Parser<'i>) -> Result<String, ()> {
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

pub(crate) fn parse_font_weight<'i>(input: &mut Parser<'i>) -> Result<u16, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.to_ascii_lowercase().as_str() {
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

/// One rule of `text-decoration-line`. The keywords are read one at a time so
/// that an ident belonging to another part of the `text-decoration` shorthand
/// ends the list instead of failing it.
#[derive(Clone, Copy)]
enum DecorationKeyword {
    Underline,
    Overline,
    LineThrough,
}

fn parse_decoration_keyword<'i>(input: &mut Parser<'i>) -> Result<DecorationKeyword, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "underline" => Ok(DecorationKeyword::Underline),
        "overline" => Ok(DecorationKeyword::Overline),
        "line-through" => Ok(DecorationKeyword::LineThrough),
        _ => Err(()),
    }
}

/// CSS `text-decoration-line`: `none | [underline || overline || line-through]`.
///
/// The three rules combine in any order and none may repeat, which is what CSS's
/// `||` means. `none` stands alone.
pub(crate) fn parse_text_decoration_line<'i>(input: &mut Parser<'i>) -> Result<TextDecorationLine, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(TextDecorationLine::NONE);
    }
    let mut line = TextDecorationLine::NONE;
    while let Ok(keyword) = input.try_parse(parse_decoration_keyword) {
        let seen = match keyword {
            DecorationKeyword::Underline => &mut line.underline,
            DecorationKeyword::Overline => &mut line.overline,
            DecorationKeyword::LineThrough => &mut line.line_through,
        };
        if *seen {
            return Err(());
        }
        *seen = true;
    }
    if line.is_none() {
        return Err(());
    }
    Ok(line)
}

/// CSS `outline-width`: `<line-width>` = `<length [0,∞]> | thin | medium | thick`
/// (CSS Basic UI 4 § 3.2).
///
/// An outline is drawn outside the border box, where a percentage has no box
/// edge to resolve against, so percentages are refused.
pub(crate) fn parse_outline_width<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    parse_line_width_px(input)
}

/// CSS `outline-offset`: `<length>`.
///
/// Signed: a negative offset pulls the outline back towards the border box, and
/// far enough in it is drawn over the box's own edge.
pub(crate) fn parse_outline_offset<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) => Ok(px),
        LengthPercentage::Percent(_) | LengthPercentage::Calc(_) => Err(()),
    }
}

/// `auto | <color>` (`scrollbar-*-color` and `accent-color`).
pub(crate) fn parse_auto_color<'i>(input: &mut Parser<'i>) -> Result<AutoColor, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(AutoColor::Auto);
    }
    parse_color(input).map(AutoColor::Color)
}

pub(crate) fn parse_border_style<'i>(input: &mut Parser<'i>) -> Result<BorderStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "none" => Ok(BorderStyle::None),
        "hidden" => Ok(BorderStyle::Hidden),
        "solid" => Ok(BorderStyle::Solid),
        "dotted" => Ok(BorderStyle::Dotted),
        "dashed" => Ok(BorderStyle::Dashed),
        "double" => Ok(BorderStyle::Double),
        _ => Err(()),
    }
}

pub(crate) fn parse_vertical_align<'i>(input: &mut Parser<'i>) -> Result<VerticalAlign, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.to_ascii_lowercase().as_str() {
            "baseline" => Ok(VerticalAlign::Baseline),
            "top" => Ok(VerticalAlign::Top),
            "middle" => Ok(VerticalAlign::Middle),
            "bottom" => Ok(VerticalAlign::Bottom),
            "sub" => Ok(VerticalAlign::Sub),
            "super" => Ok(VerticalAlign::Super),
            "text-top" => Ok(VerticalAlign::TextTop),
            "text-bottom" => Ok(VerticalAlign::TextBottom),
            _ => Err(()),
        };
    }
    parse_length_percentage(input).map(VerticalAlign::Length)
}

/// CSS `scrollbar-color`: `auto | <color> <color>`.
pub(crate) fn parse_scrollbar_colors<'i>(input: &mut Parser<'i>) -> Result<ScrollbarColors, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ScrollbarColors::Auto);
    }
    let thumb = parse_color(input)?;
    let track = parse_color(input)?;
    Ok(ScrollbarColors::Custom { thumb, track })
}

/// CSS `scrollbar-gutter`: `auto | stable && both-edges?`.
pub(crate) fn parse_scrollbar_gutter<'i>(input: &mut Parser<'i>) -> Result<ScrollbarGutter, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(ScrollbarGutter::Auto);
    }
    let mut stable = false;
    let mut both_edges = false;
    for _ in 0..2 {
        let Ok(ident) = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) else {
            break;
        };
        match ident.as_str() {
            "stable" if !stable => stable = true,
            "both-edges" if !both_edges => both_edges = true,
            _ => return Err(()),
        }
    }
    if !stable {
        return Err(());
    }
    Ok(if both_edges {
        ScrollbarGutter::StableBothEdges
    } else {
        ScrollbarGutter::Stable
    })
}

/// CSS `scroll-snap-type`: `none | [ x | y | block | inline | both ] [ mandatory | proximity ]?`.
pub(crate) fn parse_scroll_snap_type<'i>(input: &mut Parser<'i>) -> Result<ScrollSnapType, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    let axis = match ident.to_ascii_lowercase().as_str() {
        "none" => return Ok(ScrollSnapType::None),
        "x" => ScrollSnapAxis::X,
        "y" => ScrollSnapAxis::Y,
        "block" => ScrollSnapAxis::Block,
        "inline" => ScrollSnapAxis::Inline,
        "both" => ScrollSnapAxis::Both,
        _ => return Err(()),
    };
    let strictness = if let Ok(mod_ident) = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
        match mod_ident.as_str() {
            "mandatory" => ScrollSnapStrictness::Mandatory,
            "proximity" => ScrollSnapStrictness::Proximity,
            _ => return Err(()),
        }
    } else {
        ScrollSnapStrictness::Proximity
    };
    Ok(ScrollSnapType::Typed { axis, strictness })
}

fn parse_scroll_snap_align_val<'i>(input: &mut Parser<'i>) -> Result<ScrollSnapAlignValue, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "none" => Ok(ScrollSnapAlignValue::None),
        "start" => Ok(ScrollSnapAlignValue::Start),
        "end" => Ok(ScrollSnapAlignValue::End),
        "center" => Ok(ScrollSnapAlignValue::Center),
        _ => Err(()),
    }
}

/// CSS `scroll-snap-align`: `[ none | start | end | center ]{1,2}`.
pub(crate) fn parse_scroll_snap_align<'i>(input: &mut Parser<'i>) -> Result<ScrollSnapAlign, ()> {
    let block = parse_scroll_snap_align_val(input)?;
    let inline = input.try_parse(parse_scroll_snap_align_val).unwrap_or(block);
    Ok(ScrollSnapAlign { block, inline })
}

/// CSS `scroll-padding-*`: `auto | <length-percentage [0,inf]>`.
pub(crate) fn parse_scroll_padding<'i>(input: &mut Parser<'i>) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) if v.is_finite() && v >= 0.0 => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) if v.is_finite() && v >= 0.0 => Ok(LengthPercentageAuto::Percent(v)),
        LengthPercentage::Calc(id) => Ok(LengthPercentageAuto::Calc(id)),
        _ => Err(()),
    }
}

/// CSS `border-spacing`: `<length [0,inf]>{1,2}`, horizontal then vertical;
/// one length stands for both (CSS 2.1 §17.6.1).
pub(crate) fn parse_border_spacing<'i>(input: &mut Parser<'i>) -> Result<[f32; 2], ()> {
    let length = |input: &mut Parser<'i>| match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px.is_finite() && px >= 0.0 => Ok(px),
        _ => Err(()),
    };
    let horizontal = length(input)?;
    let vertical = input.try_parse(length).unwrap_or(horizontal);
    Ok([horizontal, vertical])
}

/// CSS `scroll-margin-*`: `<length>` (signed, percentages rejected).
pub(crate) fn parse_scroll_margin<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px.is_finite() => Ok(px),
        _ => Err(()),
    }
}

pub(crate) fn parse_flex_direction<'i>(input: &mut Parser<'i>) -> Result<FlexDirection, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "row" => Ok(FlexDirection::Row),
        "column" => Ok(FlexDirection::Column),
        "row-reverse" => Ok(FlexDirection::RowReverse),
        "column-reverse" => Ok(FlexDirection::ColumnReverse),
        _ => Err(()),
    }
}

pub(crate) fn parse_flex_wrap<'i>(input: &mut Parser<'i>) -> Result<FlexWrap, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "nowrap" => Ok(FlexWrap::NoWrap),
        "wrap" => Ok(FlexWrap::Wrap),
        "wrap-reverse" => Ok(FlexWrap::WrapReverse),
        _ => Err(()),
    }
}

pub(crate) fn parse_justify_content<'i>(input: &mut Parser<'i>) -> Result<JustifyContent, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "safe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(JustifyContent::SafeFlexStart),
                "flex-end" => Ok(JustifyContent::SafeFlexEnd),
                "center" => Ok(JustifyContent::SafeCenter),
                "start" => Ok(JustifyContent::SafeStart),
                "end" => Ok(JustifyContent::SafeEnd),
                "left" => Ok(JustifyContent::SafeLeft),
                "right" => Ok(JustifyContent::SafeRight),
                _ => Err(()),
            }
        }
        "unsafe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(JustifyContent::UnsafeFlexStart),
                "flex-end" => Ok(JustifyContent::UnsafeFlexEnd),
                "center" => Ok(JustifyContent::UnsafeCenter),
                "start" => Ok(JustifyContent::UnsafeStart),
                "end" => Ok(JustifyContent::UnsafeEnd),
                "left" => Ok(JustifyContent::UnsafeLeft),
                "right" => Ok(JustifyContent::UnsafeRight),
                _ => Err(()),
            }
        }
        "flex-start" => Ok(JustifyContent::FlexStart),
        "flex-end" => Ok(JustifyContent::FlexEnd),
        "center" => Ok(JustifyContent::Center),
        "space-between" => Ok(JustifyContent::SpaceBetween),
        "space-around" => Ok(JustifyContent::SpaceAround),
        "space-evenly" => Ok(JustifyContent::SpaceEvenly),
        "normal" => Ok(JustifyContent::Normal),
        "start" => Ok(JustifyContent::Start),
        "end" => Ok(JustifyContent::End),
        "stretch" => Ok(JustifyContent::Stretch),
        "left" => Ok(JustifyContent::Left),
        "right" => Ok(JustifyContent::Right),
        _ => Err(()),
    }
}

pub(crate) fn parse_align_items<'i>(input: &mut Parser<'i>) -> Result<AlignItems, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "safe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(AlignItems::SafeFlexStart),
                "flex-end" => Ok(AlignItems::SafeFlexEnd),
                "center" => Ok(AlignItems::SafeCenter),
                "start" => Ok(AlignItems::SafeStart),
                "end" => Ok(AlignItems::SafeEnd),
                "self-start" => Ok(AlignItems::SafeSelfStart),
                "self-end" => Ok(AlignItems::SafeSelfEnd),
                "left" => Ok(AlignItems::SafeLeft),
                "right" => Ok(AlignItems::SafeRight),
                _ => Err(()),
            }
        }
        "unsafe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(AlignItems::UnsafeFlexStart),
                "flex-end" => Ok(AlignItems::UnsafeFlexEnd),
                "center" => Ok(AlignItems::UnsafeCenter),
                "start" => Ok(AlignItems::UnsafeStart),
                "end" => Ok(AlignItems::UnsafeEnd),
                "self-start" => Ok(AlignItems::UnsafeSelfStart),
                "self-end" => Ok(AlignItems::UnsafeSelfEnd),
                "left" => Ok(AlignItems::UnsafeLeft),
                "right" => Ok(AlignItems::UnsafeRight),
                _ => Err(()),
            }
        }
        "first" => {
            input.expect_ident_matching("baseline").map_err(|_| ())?;
            Ok(AlignItems::FirstBaseline)
        }
        "last" => {
            input.expect_ident_matching("baseline").map_err(|_| ())?;
            Ok(AlignItems::LastBaseline)
        }
        "flex-start" => Ok(AlignItems::FlexStart),
        "flex-end" => Ok(AlignItems::FlexEnd),
        "center" => Ok(AlignItems::Center),
        "stretch" => Ok(AlignItems::Stretch),
        "baseline" => Ok(AlignItems::Baseline),
        "normal" => Ok(AlignItems::Normal),
        "start" => Ok(AlignItems::Start),
        "end" => Ok(AlignItems::End),
        "self-start" => Ok(AlignItems::SelfStart),
        "self-end" => Ok(AlignItems::SelfEnd),
        "left" => Ok(AlignItems::Left),
        "right" => Ok(AlignItems::Right),
        _ => Err(()),
    }
}

pub(crate) fn parse_align_items_with_auto<'i>(input: &mut Parser<'i>) -> Result<AlignItems, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(AlignItems::Normal);
    }
    parse_align_items(input)
}

pub(crate) fn parse_align_self<'i>(input: &mut Parser<'i>) -> Result<Option<AlignItems>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(None);
    }
    parse_align_items(input).map(Some)
}

pub(crate) fn parse_align_content<'i>(input: &mut Parser<'i>) -> Result<AlignContent, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "safe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(AlignContent::SafeFlexStart),
                "flex-end" => Ok(AlignContent::SafeFlexEnd),
                "center" => Ok(AlignContent::SafeCenter),
                "start" => Ok(AlignContent::SafeStart),
                "end" => Ok(AlignContent::SafeEnd),
                _ => Err(()),
            }
        }
        "unsafe" => {
            let pos = input.expect_ident_cloned().map_err(|_| ())?;
            match pos.to_ascii_lowercase().as_str() {
                "flex-start" => Ok(AlignContent::UnsafeFlexStart),
                "flex-end" => Ok(AlignContent::UnsafeFlexEnd),
                "center" => Ok(AlignContent::UnsafeCenter),
                "start" => Ok(AlignContent::UnsafeStart),
                "end" => Ok(AlignContent::UnsafeEnd),
                _ => Err(()),
            }
        }
        "flex-start" => Ok(AlignContent::FlexStart),
        "flex-end" => Ok(AlignContent::FlexEnd),
        "center" => Ok(AlignContent::Center),
        "space-between" => Ok(AlignContent::SpaceBetween),
        "space-around" => Ok(AlignContent::SpaceAround),
        "space-evenly" => Ok(AlignContent::SpaceEvenly),
        "stretch" => Ok(AlignContent::Stretch),
        "normal" => Ok(AlignContent::Normal),
        "start" => Ok(AlignContent::Start),
        "end" => Ok(AlignContent::End),
        _ => Err(()),
    }
}

pub(crate) fn parse_container_type<'i>(input: &mut Parser<'i>) -> Result<ContainerType, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "normal" => Ok(ContainerType::Normal),
        "inline-size" => Ok(ContainerType::InlineSize),
        "size" => Ok(ContainerType::Size),
        _ => Err(()),
    }
}

pub(crate) fn parse_font_style<'i>(input: &mut Parser<'i>) -> Result<FontStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "normal" => Ok(FontStyle::Normal),
        "italic" => Ok(FontStyle::Italic),
        "oblique" => Ok(FontStyle::Oblique),
        _ => Err(()),
    }
}

/// CSS `<line-width>`: `<length [0,∞]> | thin | medium | thick`
/// (CSS Backgrounds and Borders 3 § 3.3).
pub(crate) fn parse_line_width_px<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.to_ascii_lowercase().as_str() {
            "thin" => Ok(1.0),
            "medium" => Ok(3.0),
            "thick" => Ok(5.0),
            _ => Err(()),
        };
    }
    if let Ok(px) = input.try_parse(|input| match calc::parse(input)? {
        calc::Value::Px(px) if px.is_finite() => Ok(px.max(0.0)),
        _ => Err(()),
    }) {
        return Ok(px);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension { value, ref unit, .. } => crate::dimension::in_absolute_length_unit(value, unit)
            .filter(|px| px.is_finite() && *px >= 0.0)
            .ok_or(()),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}

pub(crate) fn parse_line_width<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, ()> {
    parse_line_width_px(input).map(LengthPercentage::Px)
}

pub(crate) fn parse_background_box_list<'i>(input: &mut Parser<'i>) -> Result<Vec<BackgroundBox>, ()> {
    super::advanced::parse_comma_list(input, parse_background_box)
}

pub(crate) fn parse_background_box<'i>(input: &mut Parser<'i>) -> Result<BackgroundBox, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "border-box" => Ok(BackgroundBox::BorderBox),
        "padding-box" => Ok(BackgroundBox::PaddingBox),
        "content-box" => Ok(BackgroundBox::ContentBox),
        _ => Err(()),
    }
}

/// CSS `outline-style`: `none | solid | dotted | dashed`.
///
/// The registry row publishes the same spellings for the editor; this is the
/// one place they are mapped to values, and the form the `outline` shorthand
/// reads, which needs a parser it can rewind past.
pub(crate) fn parse_outline_style<'i>(input: &mut Parser<'i>) -> Result<OutlineStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "none" => Ok(OutlineStyle::None),
        "solid" => Ok(OutlineStyle::Solid),
        "dotted" => Ok(OutlineStyle::Dotted),
        "dashed" => Ok(OutlineStyle::Dashed),
        _ => Err(()),
    }
}

/// CSS `text-decoration-style`: `solid | double | dotted | dashed | wavy`.
///
/// The registry row parses the same list; this is the form the `text-decoration`
/// shorthand reads, which needs a parser it can rewind past.
pub(crate) fn parse_text_decoration_style<'i>(input: &mut Parser<'i>) -> Result<TextDecorationStyle, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    match ident.to_ascii_lowercase().as_str() {
        "solid" => Ok(TextDecorationStyle::Solid),
        "double" => Ok(TextDecorationStyle::Double),
        "dotted" => Ok(TextDecorationStyle::Dotted),
        "dashed" => Ok(TextDecorationStyle::Dashed),
        "wavy" => Ok(TextDecorationStyle::Wavy),
        _ => Err(()),
    }
}

/// CSS `text-decoration-thickness`: `auto | <length>`.
///
/// A percentage has no form here: CSS resolves one against the font size, which
/// `auto` already follows through the font's own thickness.
pub(crate) fn parse_text_decoration_thickness<'i>(input: &mut Parser<'i>) -> Result<TextDecorationThickness, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(TextDecorationThickness::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(value) if value >= 0.0 => Ok(TextDecorationThickness::Px(value)),
        _ => Err(()),
    }
}
