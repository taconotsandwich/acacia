use super::super::*;
use super::{expand_four, parse_shorthand_lp, parse_shorthand_lpa};

pub(super) fn expand_flex<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (grow, shrink, basis) = parse_flex_components(input)?;
    Ok(vec![
        CssProperty::FlexGrow(grow),
        CssProperty::FlexShrink(shrink),
        CssProperty::FlexBasis(basis),
    ])
}

/// `flex-flow: <'flex-direction'> || <'flex-wrap'>`.
pub(super) fn expand_flex_flow<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut direction = None;
    let mut wrap = None;
    while !input.is_exhausted() {
        if direction.is_none()
            && let Ok(v) = input.try_parse(parse_flex_direction)
        {
            direction = Some(v);
            continue;
        }
        if wrap.is_none()
            && let Ok(v) = input.try_parse(parse_flex_wrap)
        {
            wrap = Some(v);
            continue;
        }
        return Err(());
    }
    if direction.is_none() && wrap.is_none() {
        return Err(());
    }
    Ok(vec![
        CssProperty::FlexDirection(direction.unwrap_or(FlexDirection::Row)),
        CssProperty::FlexWrap(wrap.unwrap_or(FlexWrap::NoWrap)),
    ])
}

/// `gap: <row-gap> <column-gap>?`. One value sets both axes.
pub(super) fn expand_gap<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let row = parse_gap(input)?;
    let column = input.try_parse(parse_gap).unwrap_or(row);
    Ok(vec![CssProperty::RowGap(row), CssProperty::ColumnGap(column)])
}

/// `overflow: <overflow-x> <overflow-y>?`. One value sets both axes.
pub(super) fn expand_overflow<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let x = parse_overflow(input)?;
    let y = input.try_parse(parse_overflow).unwrap_or(x);
    Ok(vec![CssProperty::OverflowX(x), CssProperty::OverflowY(y)])
}

pub(super) fn expand_overscroll_behavior<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let x = parse_overscroll(input)?;
    let y = input.try_parse(parse_overscroll).unwrap_or(x);
    Ok(vec![
        CssProperty::OverscrollBehaviorX(x),
        CssProperty::OverscrollBehaviorY(y),
    ])
}

pub(super) fn expand_margin<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lpa(input)?)?;
    Ok(vec![
        CssProperty::MarginTop(t),
        CssProperty::MarginRight(r),
        CssProperty::MarginBottom(b),
        CssProperty::MarginLeft(l),
    ])
}

pub(super) fn expand_padding<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lp(input)?)?;
    Ok(vec![
        CssProperty::PaddingTop(t),
        CssProperty::PaddingRight(r),
        CssProperty::PaddingBottom(b),
        CssProperty::PaddingLeft(l),
    ])
}

pub(super) fn expand_inset<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lpa(input)?)?;
    Ok(vec![
        CssProperty::Top(t),
        CssProperty::Right(r),
        CssProperty::Bottom(b),
        CssProperty::Left(l),
    ])
}

/// `place-items: <'align-items'> <'justify-items'>?`.
pub(super) fn expand_place_items<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let align = parse_align_items(input)?;
    let justify = if input.is_exhausted() {
        align
    } else {
        parse_align_items(input)?
    };
    Ok(vec![CssProperty::AlignItems(align), CssProperty::JustifyItems(justify)])
}

fn align_content_to_justify_content(align: AlignContent) -> Option<JustifyContent> {
    match align {
        AlignContent::FlexStart => Some(JustifyContent::FlexStart),
        AlignContent::FlexEnd => Some(JustifyContent::FlexEnd),
        AlignContent::Center => Some(JustifyContent::Center),
        AlignContent::SpaceBetween => Some(JustifyContent::SpaceBetween),
        AlignContent::SpaceAround => Some(JustifyContent::SpaceAround),
        AlignContent::SpaceEvenly => Some(JustifyContent::SpaceEvenly),
        AlignContent::Stretch => None,
    }
}

/// `place-content: <'align-content'> <'justify-content'>?`.
pub(super) fn expand_place_content<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let align = parse_align_content(input)?;
    let justify = if input.is_exhausted() {
        align_content_to_justify_content(align).ok_or(())?
    } else {
        parse_justify_content(input)?
    };
    Ok(vec![
        CssProperty::AlignContent(align),
        CssProperty::JustifyContent(justify),
    ])
}

/// `place-self: <'align-self'> <'justify-self'>?`.
pub(super) fn expand_place_self<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let align = parse_align_self(input)?;
    let justify = if input.is_exhausted() {
        align
    } else {
        parse_align_self(input)?
    };
    Ok(vec![CssProperty::AlignSelf(align), CssProperty::JustifySelf(justify)])
}

/// `grid-template: none | <'grid-template-rows'> / <'grid-template-columns'>`.
pub(super) fn expand_grid_template<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    if input
        .try_parse(|i| {
            i.expect_ident_matching("none").map_err(|_| ())?;
            if i.is_exhausted() { Ok(()) } else { Err(()) }
        })
        .is_ok()
    {
        return Ok(vec![
            CssProperty::GridTemplateRows(Vec::new()),
            CssProperty::GridTemplateColumns(Vec::new()),
        ]);
    }
    let rows = super::super::grid_tracks::parse_track_list_prefix(input)?;
    input.expect_delim('/').map_err(|_| ())?;
    let cols = super::super::grid_tracks::parse_track_list(input)?;
    Ok(vec![
        CssProperty::GridTemplateRows(rows),
        CssProperty::GridTemplateColumns(cols),
    ])
}

/// `grid-area: <grid-line> [ / <grid-line> ]{0,3}`.
pub(super) fn expand_grid_area<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut lines = Vec::with_capacity(4);
    lines.push(parse_grid_line_value(input)?);
    while input.try_parse(|i| i.expect_delim('/')).is_ok() {
        if lines.len() >= 4 {
            return Err(());
        }
        lines.push(parse_grid_line_value(input)?);
    }
    let (row_start, col_start, row_end, col_end) = match lines.as_slice() {
        [rs] => (*rs, None, None, None),
        [rs, cs] => (*rs, *cs, None, None),
        [rs, cs, re] => (*rs, *cs, *re, None),
        [rs, cs, re, ce] => (*rs, *cs, *re, *ce),
        _ => return Err(()),
    };
    Ok(vec![
        CssProperty::GridRow(GridLine {
            start: row_start,
            end: row_end,
        }),
        CssProperty::GridColumn(GridLine {
            start: col_start,
            end: col_end,
        }),
    ])
}

/// `container: <'container-name'> [ / <'container-type'> ]?`.
pub(super) fn expand_container<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let name = parse_container_name(input)?;
    let kind = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_container_type(input)?
    } else {
        ContainerType::Normal
    };
    Ok(vec![CssProperty::ContainerName(name), CssProperty::ContainerType(kind)])
}
