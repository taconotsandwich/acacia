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

/// `interest-delay: <'interest-delay-start'> <'interest-delay-end'>?`.
pub(super) fn expand_interest_delay<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_interest_delay(input)?;
    let end = input.try_parse(parse_interest_delay).unwrap_or(start);
    Ok(vec![
        CssProperty::InterestDelayStart(start),
        CssProperty::InterestDelayEnd(end),
    ])
}

pub(super) fn expand_margin<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lpa(input, parse_margin)?)?;
    Ok(vec![
        CssProperty::MarginTop(t),
        CssProperty::MarginRight(r),
        CssProperty::MarginBottom(b),
        CssProperty::MarginLeft(l),
    ])
}

/// Logical size shorthands for `horizontal-tb`.
pub(super) fn expand_inline_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Width(parse_sizing_length(input)?)])
}

pub(super) fn expand_block_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Height(parse_sizing_length(input)?)])
}

pub(super) fn expand_min_inline_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MinWidth(parse_sizing_length(input)?)])
}

pub(super) fn expand_max_inline_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MaxWidth(parse_max_sizing_length(input)?)])
}

pub(super) fn expand_min_block_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MinHeight(parse_sizing_length(input)?)])
}

pub(super) fn expand_max_block_size<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MaxHeight(parse_max_sizing_length(input)?)])
}

pub(super) fn expand_margin_inline<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_margin(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_margin(input)?
    };
    Ok(vec![CssProperty::MarginLeft(start), CssProperty::MarginRight(end)])
}

pub(super) fn expand_margin_inline_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MarginLeft(parse_margin(input)?)])
}

pub(super) fn expand_margin_inline_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MarginRight(parse_margin(input)?)])
}

pub(super) fn expand_margin_block<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_margin(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_margin(input)?
    };
    Ok(vec![CssProperty::MarginTop(start), CssProperty::MarginBottom(end)])
}

pub(super) fn expand_margin_block_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MarginTop(parse_margin(input)?)])
}

pub(super) fn expand_margin_block_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::MarginBottom(parse_margin(input)?)])
}

pub(super) fn expand_padding_inline<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_length_percentage(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_length_percentage(input)?
    };
    Ok(vec![CssProperty::PaddingLeft(start), CssProperty::PaddingRight(end)])
}

pub(super) fn expand_padding_inline_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::PaddingLeft(parse_length_percentage(input)?)])
}

pub(super) fn expand_padding_inline_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::PaddingRight(parse_length_percentage(input)?)])
}

pub(super) fn expand_padding_block<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_length_percentage(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_length_percentage(input)?
    };
    Ok(vec![CssProperty::PaddingTop(start), CssProperty::PaddingBottom(end)])
}

pub(super) fn expand_padding_block_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::PaddingTop(parse_length_percentage(input)?)])
}

pub(super) fn expand_padding_block_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::PaddingBottom(parse_length_percentage(input)?)])
}

pub(super) fn expand_grid_row_gap<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::RowGap(parse_gap(input)?)])
}

pub(super) fn expand_grid_column_gap<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::ColumnGap(parse_gap(input)?)])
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

pub(super) fn expand_scroll_padding<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_scroll_padding) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::ScrollPaddingTop(t),
        CssProperty::ScrollPaddingRight(r),
        CssProperty::ScrollPaddingBottom(b),
        CssProperty::ScrollPaddingLeft(l),
    ])
}

pub(super) fn expand_scroll_margin<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_scroll_margin) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(vec![
        CssProperty::ScrollMarginTop(t),
        CssProperty::ScrollMarginRight(r),
        CssProperty::ScrollMarginBottom(b),
        CssProperty::ScrollMarginLeft(l),
    ])
}

pub(super) fn expand_inset<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let (t, r, b, l) = expand_four(parse_shorthand_lpa(input, parse_inset)?)?;
    Ok(vec![
        CssProperty::Top(t),
        CssProperty::Right(r),
        CssProperty::Bottom(b),
        CssProperty::Left(l),
    ])
}

/// `inset-block: <'top'>{1,2}`. One value sets both block-start and block-end.
pub(super) fn expand_inset_block<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_inset(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_inset(input)?
    };
    Ok(vec![CssProperty::Top(start), CssProperty::Bottom(end)])
}

pub(super) fn expand_inset_block_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Top(parse_inset(input)?)])
}

pub(super) fn expand_inset_block_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Bottom(parse_inset(input)?)])
}

/// `inset-inline: <'top'>{1,2}`. One value sets both inline-start and inline-end;
/// the cascade flips `left` and `right` under `direction: rtl`.
pub(super) fn expand_inset_inline<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let start = parse_inset(input)?;
    let end = if input.is_exhausted() {
        start
    } else {
        parse_inset(input)?
    };
    Ok(vec![CssProperty::Left(start), CssProperty::Right(end)])
}

pub(super) fn expand_inset_inline_start<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Left(parse_inset(input)?)])
}

pub(super) fn expand_inset_inline_end<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    Ok(vec![CssProperty::Right(parse_inset(input)?)])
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
        AlignContent::Stretch => Some(JustifyContent::Stretch),
        AlignContent::Normal => Some(JustifyContent::Normal),
        AlignContent::Start => Some(JustifyContent::Start),
        AlignContent::End => Some(JustifyContent::End),
        AlignContent::SafeFlexStart => Some(JustifyContent::SafeFlexStart),
        AlignContent::SafeFlexEnd => Some(JustifyContent::SafeFlexEnd),
        AlignContent::SafeCenter => Some(JustifyContent::SafeCenter),
        AlignContent::SafeStart => Some(JustifyContent::SafeStart),
        AlignContent::SafeEnd => Some(JustifyContent::SafeEnd),
        AlignContent::UnsafeFlexStart => Some(JustifyContent::UnsafeFlexStart),
        AlignContent::UnsafeFlexEnd => Some(JustifyContent::UnsafeFlexEnd),
        AlignContent::UnsafeCenter => Some(JustifyContent::UnsafeCenter),
        AlignContent::UnsafeStart => Some(JustifyContent::UnsafeStart),
        AlignContent::UnsafeEnd => Some(JustifyContent::UnsafeEnd),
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

/// `grid`: CSS Grid 2 § 7.4 shorthand setting all six template and auto
/// track longhands.
pub(super) fn expand_grid<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let auto_track = || vec![TrackSize::single(TrackBreadth::Auto)];
    if let Ok(dense) = input.try_parse(parse_auto_flow_clause) {
        let auto_rows = input
            .try_parse(super::super::grid_tracks::parse_auto_track_list_prefix)
            .unwrap_or_else(|()| auto_track());
        input.expect_delim('/').map_err(|_| ())?;
        let cols = super::super::grid_tracks::parse_track_list(input)?;
        let flow = if dense {
            GridAutoFlow::RowDense
        } else {
            GridAutoFlow::Row
        };
        return Ok(vec![
            CssProperty::GridTemplateRows(Vec::new()),
            CssProperty::GridTemplateColumns(cols),
            CssProperty::GridTemplateAreas(GridTemplateAreas::default()),
            CssProperty::GridAutoFlow(flow),
            CssProperty::GridAutoRows(auto_rows),
            CssProperty::GridAutoColumns(auto_track()),
        ]);
    }
    if let Ok(result) = input.try_parse(|i| {
        let rows = super::super::grid_tracks::parse_track_list_prefix(i)?;
        i.expect_delim('/').map_err(|_| ())?;
        let dense = parse_auto_flow_clause(i)?;
        let auto_cols = i
            .try_parse(super::super::grid_tracks::parse_auto_track_list)
            .unwrap_or_else(|()| auto_track());
        let flow = if dense {
            GridAutoFlow::ColumnDense
        } else {
            GridAutoFlow::Column
        };
        Ok::<_, ()>(vec![
            CssProperty::GridTemplateRows(rows),
            CssProperty::GridTemplateColumns(Vec::new()),
            CssProperty::GridTemplateAreas(GridTemplateAreas::default()),
            CssProperty::GridAutoFlow(flow),
            CssProperty::GridAutoRows(auto_track()),
            CssProperty::GridAutoColumns(auto_cols),
        ])
    }) {
        return Ok(result);
    }
    let mut expanded = expand_grid_template(input)?;
    expanded.push(CssProperty::GridAutoFlow(GridAutoFlow::Row));
    expanded.push(CssProperty::GridAutoRows(auto_track()));
    expanded.push(CssProperty::GridAutoColumns(auto_track()));
    Ok(expanded)
}

fn parse_auto_flow_clause<'i>(input: &mut Parser<'i>) -> Result<bool, ()> {
    let mut saw_flow = false;
    let mut dense = false;
    while !input.is_exhausted() {
        if !saw_flow
            && input
                .try_parse(|i| i.expect_ident_matching("auto-flow"))
                .is_ok()
        {
            saw_flow = true;
            continue;
        }
        if !dense && input.try_parse(|i| i.expect_ident_matching("dense")).is_ok() {
            dense = true;
            continue;
        }
        break;
    }
    saw_flow.then_some(dense).ok_or(())
}

/// `grid-template: none | <'grid-template-rows'> / <'grid-template-columns'> |`
/// `[ <line-names>? <string> <track-size>? <line-names>? ]+ [ / <explicit-track-list> ]?`.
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
            CssProperty::GridTemplateAreas(GridTemplateAreas::default()),
        ]);
    }
    if let Ok(expanded) = input.try_parse(expand_grid_template_with_areas) {
        return Ok(expanded);
    }
    let rows = super::super::grid_tracks::parse_track_list_prefix(input)?;
    input.expect_delim('/').map_err(|_| ())?;
    let cols = super::super::grid_tracks::parse_track_list(input)?;
    Ok(vec![
        CssProperty::GridTemplateRows(rows),
        CssProperty::GridTemplateColumns(cols),
        CssProperty::GridTemplateAreas(GridTemplateAreas::default()),
    ])
}

fn expand_grid_template_with_areas<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let mut rows = Vec::new();
    let mut area_rows = Vec::new();
    while !input.is_exhausted() {
        while let Ok(names) = input.try_parse(super::super::grid_tracks::read_line_names) {
            if !names.is_empty() {
                rows.push(TrackComponent::LineNames(names));
            }
        }
        if input.is_exhausted() {
            break;
        }
        let state = input.state();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            input.reset(&state);
            break;
        }
        let raw = input.expect_string().map_err(|_| ())?.as_ref().to_owned();
        area_rows.push(super::super::advanced::parse_grid_area_row(&raw)?);
        let size = input
            .try_parse(super::super::grid_tracks::read_track)
            .unwrap_or_else(|()| TrackSize::single(TrackBreadth::Auto));
        rows.push(TrackComponent::Single(size));
    }
    if area_rows.is_empty() {
        return Err(());
    }
    let areas = super::super::advanced::build_grid_template_areas(area_rows)?;
    let cols = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        super::super::grid_tracks::parse_track_list(input)?
    } else {
        Vec::new()
    };
    Ok(vec![
        CssProperty::GridTemplateRows(rows),
        CssProperty::GridTemplateColumns(cols),
        CssProperty::GridTemplateAreas(areas),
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
    let named_fallback = |edge: &GridEdge| match edge {
        GridEdge::Named(name) => GridEdge::Named(name.clone()),
        _ => GridEdge::Auto,
    };
    let (row_start, col_start, row_end, col_end) = match lines.as_slice() {
        [rs] => {
            let cs = named_fallback(rs);
            let re = named_fallback(rs);
            let ce = named_fallback(&cs);
            (rs.clone(), cs, re, ce)
        }
        [rs, cs] => (rs.clone(), cs.clone(), named_fallback(rs), named_fallback(cs)),
        [rs, cs, re] => (rs.clone(), cs.clone(), re.clone(), named_fallback(cs)),
        [rs, cs, re, ce] => (rs.clone(), cs.clone(), re.clone(), ce.clone()),
        _ => return Err(()),
    };
    Ok(vec![
        CssProperty::GridRowStart(row_start),
        CssProperty::GridColumnStart(col_start),
        CssProperty::GridRowEnd(row_end),
        CssProperty::GridColumnEnd(col_end),
    ])
}

/// `grid-column: <grid-line> [ / <grid-line> ]?`.
pub(super) fn expand_grid_column<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let spec = super::super::advanced::parse_grid_line(input)?;
    Ok(vec![
        CssProperty::GridColumnStart(spec.start),
        CssProperty::GridColumnEnd(spec.end),
    ])
}

/// `grid-row: <grid-line> [ / <grid-line> ]?`.
pub(super) fn expand_grid_row<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let spec = super::super::advanced::parse_grid_line(input)?;
    Ok(vec![
        CssProperty::GridRowStart(spec.start),
        CssProperty::GridRowEnd(spec.end),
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
