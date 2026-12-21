use crate::calc_style::{
    AnchoredSizes, DeferredLimit, LayoutStyle, NodeCalc, components_have_calc, convert_track_list_with,
    convert_track_sizing_with, tracks_have_calc,
};
use acacia_text::Direction;
use acacia_ui_style::{
    AlignContent, AlignItems, BoxSizing, CalcId, Clear, ComputedStyle, Display, FlexDirection, FlexWrap, Float,
    GridAutoFlow, GridEdge, GridLine, GridPlacementSpec, GridTemplateAreas, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Overflow, OverflowAxes, Position, ScrollbarGutter, ScrollbarWidth, Sides, TrackComponent,
    TrackSize,
};
use taffy::prelude::TaffyGridLine;

pub const DEFAULT_SCROLLBAR_WIDTH: f32 = 12.0;
pub const THIN_SCROLLBAR_WIDTH: f32 = 6.0;

fn convert_limit_slot(value: &LengthPercentageAuto) -> (taffy::LengthPercentageAuto, Option<DeferredLimit>) {
    match value {
        LengthPercentageAuto::Px(v) => (taffy::LengthPercentageAuto::length(*v), None),
        LengthPercentageAuto::Percent(v) => (taffy::LengthPercentageAuto::percent(*v / 100.0), None),
        LengthPercentageAuto::Calc(id) => (taffy::LengthPercentageAuto::auto(), Some(DeferredLimit::Calc(*id))),
        LengthPercentageAuto::MinContent => (taffy::LengthPercentageAuto::auto(), Some(DeferredLimit::MinContent)),
        LengthPercentageAuto::MaxContent => (taffy::LengthPercentageAuto::auto(), Some(DeferredLimit::MaxContent)),
        LengthPercentageAuto::FitContent => (taffy::LengthPercentageAuto::auto(), Some(DeferredLimit::FitContent)),
        LengthPercentageAuto::Stretch => (taffy::LengthPercentageAuto::auto(), Some(DeferredLimit::Stretch)),
        LengthPercentageAuto::Auto | LengthPercentageAuto::None | LengthPercentageAuto::Content => {
            (taffy::LengthPercentageAuto::auto(), None)
        }
    }
}

fn convert_lpa_slot(
    value: &LengthPercentageAuto,
    calc_placeholder: taffy::LengthPercentageAuto,
) -> (taffy::LengthPercentageAuto, Option<CalcId>) {
    match value {
        LengthPercentageAuto::Px(v) => (taffy::LengthPercentageAuto::length(*v), None),
        LengthPercentageAuto::Percent(v) => (taffy::LengthPercentageAuto::percent(*v / 100.0), None),
        LengthPercentageAuto::Calc(id) => (calc_placeholder, Some(*id)),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content
        | LengthPercentageAuto::Stretch => (taffy::LengthPercentageAuto::auto(), None),
    }
}

fn convert_lp_slot(value: &LengthPercentage) -> (taffy::LengthPercentage, Option<CalcId>) {
    match value {
        LengthPercentage::Px(v) => (taffy::LengthPercentage::length(*v), None),
        LengthPercentage::Percent(v) => (taffy::LengthPercentage::percent(*v / 100.0), None),
        LengthPercentage::Calc(id) => (taffy::LengthPercentage::length(0.0), Some(*id)),
    }
}

fn convert_dimension_slot(value: &LengthPercentageAuto) -> (taffy::Dimension, Option<CalcId>) {
    match value {
        LengthPercentageAuto::Px(v) => (taffy::Dimension::length(*v), None),
        LengthPercentageAuto::Percent(v) => (taffy::Dimension::percent(*v / 100.0), None),
        LengthPercentageAuto::Calc(id) => (taffy::Dimension::auto(), Some(*id)),
        LengthPercentageAuto::MinContent => (taffy::Dimension::min_content(), None),
        LengthPercentageAuto::MaxContent => (taffy::Dimension::max_content(), None),
        LengthPercentageAuto::FitContent => (taffy::Dimension::fit_content(), None),
        LengthPercentageAuto::Content => (taffy::Dimension::content(), None),
        LengthPercentageAuto::Stretch => (taffy::Dimension::stretch(), None),
        LengthPercentageAuto::Auto | LengthPercentageAuto::None => (taffy::Dimension::auto(), None),
    }
}

fn convert_sides_lpa_slots(
    sides: &Sides<LengthPercentageAuto>,
    calc_placeholder: taffy::LengthPercentageAuto,
) -> (taffy::Rect<taffy::LengthPercentageAuto>, taffy::Rect<Option<CalcId>>) {
    let (left, calc_left) = convert_lpa_slot(&sides.left, calc_placeholder);
    let (right, calc_right) = convert_lpa_slot(&sides.right, calc_placeholder);
    let (top, calc_top) = convert_lpa_slot(&sides.top, calc_placeholder);
    let (bottom, calc_bottom) = convert_lpa_slot(&sides.bottom, calc_placeholder);
    (
        taffy::Rect {
            left,
            right,
            top,
            bottom,
        },
        taffy::Rect {
            left: calc_left,
            right: calc_right,
            top: calc_top,
            bottom: calc_bottom,
        },
    )
}

fn convert_sides_lp_slots(
    sides: &Sides<LengthPercentage>,
) -> (taffy::Rect<taffy::LengthPercentage>, taffy::Rect<Option<CalcId>>) {
    let (left, calc_left) = convert_lp_slot(&sides.left);
    let (right, calc_right) = convert_lp_slot(&sides.right);
    let (top, calc_top) = convert_lp_slot(&sides.top);
    let (bottom, calc_bottom) = convert_lp_slot(&sides.bottom);
    (
        taffy::Rect {
            left,
            right,
            top,
            bottom,
        },
        taffy::Rect {
            left: calc_left,
            right: calc_right,
            top: calc_top,
            bottom: calc_bottom,
        },
    )
}

fn convert_float(float: Float) -> taffy::Float {
    match float {
        Float::None => taffy::Float::None,
        Float::Left => taffy::Float::Left,
        Float::Right => taffy::Float::Right,
    }
}

fn convert_clear(clear: Clear) -> taffy::Clear {
    match clear {
        Clear::None => taffy::Clear::None,
        Clear::Left => taffy::Clear::Left,
        Clear::Right => taffy::Clear::Right,
        Clear::Both => taffy::Clear::Both,
    }
}

fn convert_display(display: &Display, is_replaced: bool) -> taffy::Display {
    match display {
        Display::Flex | Display::InlineFlex | Display::TableRow => taffy::Display::Flex,
        Display::Grid | Display::InlineGrid => taffy::Display::Grid,
        Display::FlowRoot
        | Display::InlineBlock
        | Display::Table
        | Display::InlineTable
        | Display::TableCell
        | Display::TableCaption => taffy::Display::FlowRoot,
        Display::Inline if is_replaced => taffy::Display::FlowRoot,
        Display::Block
        | Display::Inline
        | Display::ListItem
        | Display::TableHeaderGroup
        | Display::TableRowGroup
        | Display::TableFooterGroup => taffy::Display::Block,
        // Columns and column groups give a table its columns; they make no
        // box of their own (CSS 2.1 §17.2).
        Display::None | Display::Contents | Display::TableColumn | Display::TableColumnGroup => taffy::Display::None,
    }
}

fn convert_direction(dir: Direction) -> taffy::Direction {
    match dir {
        Direction::Rtl => taffy::Direction::Rtl,
        Direction::Ltr => taffy::Direction::Ltr,
    }
}

fn convert_flex_direction(dir: &FlexDirection) -> taffy::FlexDirection {
    match dir {
        FlexDirection::Row => taffy::FlexDirection::Row,
        FlexDirection::Column => taffy::FlexDirection::Column,
        FlexDirection::RowReverse => taffy::FlexDirection::RowReverse,
        FlexDirection::ColumnReverse => taffy::FlexDirection::ColumnReverse,
    }
}

fn convert_justify_content(jc: &JustifyContent, direction: Direction, horizontal_axis: bool) -> taffy::JustifyContent {
    let left = if horizontal_axis && direction == Direction::Rtl {
        taffy::JustifyContent::END
    } else {
        taffy::JustifyContent::START
    };
    let right = if !horizontal_axis || direction == Direction::Rtl {
        taffy::JustifyContent::START
    } else {
        taffy::JustifyContent::END
    };
    match jc {
        JustifyContent::FlexStart => taffy::JustifyContent::FLEX_START,
        JustifyContent::FlexEnd => taffy::JustifyContent::FLEX_END,
        JustifyContent::Center => taffy::JustifyContent::CENTER,
        JustifyContent::SpaceBetween => taffy::JustifyContent::SPACE_BETWEEN,
        JustifyContent::SpaceAround => taffy::JustifyContent::SPACE_AROUND,
        JustifyContent::SpaceEvenly => taffy::JustifyContent::SPACE_EVENLY,
        JustifyContent::Normal => taffy::JustifyContent::NORMAL,
        JustifyContent::Start => taffy::JustifyContent::START,
        JustifyContent::End => taffy::JustifyContent::END,
        JustifyContent::Stretch => taffy::JustifyContent::STRETCH,
        JustifyContent::Left => left,
        JustifyContent::Right => right,
        JustifyContent::SafeFlexStart => taffy::JustifyContent::FLEX_START.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeFlexEnd => taffy::JustifyContent::FLEX_END.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeCenter => taffy::JustifyContent::CENTER.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeStart => taffy::JustifyContent::START.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeEnd => taffy::JustifyContent::END.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeLeft => left.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::SafeRight => right.with_safety(taffy::AlignmentSafety::Safe),
        JustifyContent::UnsafeFlexStart => {
            taffy::JustifyContent::FLEX_START.with_safety(taffy::AlignmentSafety::Unsafe)
        }
        JustifyContent::UnsafeFlexEnd => taffy::JustifyContent::FLEX_END.with_safety(taffy::AlignmentSafety::Unsafe),
        JustifyContent::UnsafeCenter => taffy::JustifyContent::CENTER.with_safety(taffy::AlignmentSafety::Unsafe),
        JustifyContent::UnsafeStart => taffy::JustifyContent::START.with_safety(taffy::AlignmentSafety::Unsafe),
        JustifyContent::UnsafeEnd => taffy::JustifyContent::END.with_safety(taffy::AlignmentSafety::Unsafe),
        JustifyContent::UnsafeLeft => left.with_safety(taffy::AlignmentSafety::Unsafe),
        JustifyContent::UnsafeRight => right.with_safety(taffy::AlignmentSafety::Unsafe),
    }
}

fn convert_align_items(
    ai: &AlignItems,
    direction: Direction,
    inline_axis: bool,
    last_baseline_fallback_end: bool,
) -> taffy::AlignItems {
    let left = if inline_axis && direction == Direction::Rtl {
        taffy::AlignItems::END
    } else {
        taffy::AlignItems::START
    };
    let right = if !inline_axis || direction == Direction::Rtl {
        taffy::AlignItems::START
    } else {
        taffy::AlignItems::END
    };
    match ai {
        AlignItems::FlexStart => taffy::AlignItems::FLEX_START,
        AlignItems::FlexEnd => taffy::AlignItems::FLEX_END,
        AlignItems::Center => taffy::AlignItems::CENTER,
        AlignItems::Stretch => taffy::AlignItems::STRETCH,
        AlignItems::Baseline | AlignItems::FirstBaseline => taffy::AlignItems::BASELINE,
        AlignItems::LastBaseline => {
            if last_baseline_fallback_end {
                taffy::AlignItems::END
            } else {
                taffy::AlignItems::BASELINE
            }
        }
        AlignItems::Normal => taffy::AlignItems::NORMAL,
        AlignItems::Start => taffy::AlignItems::START,
        AlignItems::End => taffy::AlignItems::END,
        AlignItems::SelfStart => taffy::AlignItems::SELF_START,
        AlignItems::SelfEnd => taffy::AlignItems::SELF_END,
        AlignItems::Left => left,
        AlignItems::Right => right,
        AlignItems::SafeFlexStart => taffy::AlignItems::FLEX_START.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeFlexEnd => taffy::AlignItems::FLEX_END.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeCenter => taffy::AlignItems::CENTER.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeStart => taffy::AlignItems::START.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeEnd => taffy::AlignItems::END.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeSelfStart => taffy::AlignItems::SELF_START.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeSelfEnd => taffy::AlignItems::SELF_END.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeLeft => left.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::SafeRight => right.with_safety(taffy::AlignmentSafety::Safe),
        AlignItems::UnsafeFlexStart => taffy::AlignItems::FLEX_START.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeFlexEnd => taffy::AlignItems::FLEX_END.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeCenter => taffy::AlignItems::CENTER.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeStart => taffy::AlignItems::START.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeEnd => taffy::AlignItems::END.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeSelfStart => taffy::AlignItems::SELF_START.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeSelfEnd => taffy::AlignItems::SELF_END.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeLeft => left.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignItems::UnsafeRight => right.with_safety(taffy::AlignmentSafety::Unsafe),
    }
}

/// Taffy treats `normal` as `stretch` in flex and grid containers, so the initial
/// computed value maps to the same distribution the default would have produced.
fn convert_align_content(ac: &AlignContent) -> taffy::AlignContent {
    match ac {
        AlignContent::FlexStart => taffy::AlignContent::FLEX_START,
        AlignContent::FlexEnd => taffy::AlignContent::FLEX_END,
        AlignContent::Center => taffy::AlignContent::CENTER,
        AlignContent::SpaceBetween => taffy::AlignContent::SPACE_BETWEEN,
        AlignContent::SpaceAround => taffy::AlignContent::SPACE_AROUND,
        AlignContent::SpaceEvenly => taffy::AlignContent::SPACE_EVENLY,
        AlignContent::Stretch => taffy::AlignContent::STRETCH,
        AlignContent::Normal => taffy::AlignContent::NORMAL,
        AlignContent::Start => taffy::AlignContent::START,
        AlignContent::End => taffy::AlignContent::END,
        AlignContent::SafeFlexStart => taffy::AlignContent::FLEX_START.with_safety(taffy::AlignmentSafety::Safe),
        AlignContent::SafeFlexEnd => taffy::AlignContent::FLEX_END.with_safety(taffy::AlignmentSafety::Safe),
        AlignContent::SafeCenter => taffy::AlignContent::CENTER.with_safety(taffy::AlignmentSafety::Safe),
        AlignContent::SafeStart => taffy::AlignContent::START.with_safety(taffy::AlignmentSafety::Safe),
        AlignContent::SafeEnd => taffy::AlignContent::END.with_safety(taffy::AlignmentSafety::Safe),
        AlignContent::UnsafeFlexStart => taffy::AlignContent::FLEX_START.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignContent::UnsafeFlexEnd => taffy::AlignContent::FLEX_END.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignContent::UnsafeCenter => taffy::AlignContent::CENTER.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignContent::UnsafeStart => taffy::AlignContent::START.with_safety(taffy::AlignmentSafety::Unsafe),
        AlignContent::UnsafeEnd => taffy::AlignContent::END.with_safety(taffy::AlignmentSafety::Unsafe),
    }
}

/// Taffy defaults to `border-box`, so the CSS initial `content-box` has to be
/// written out: without this the sizing longhands would keep naming the border
/// box and padding would silently eat the content.
fn convert_box_sizing(sizing: &BoxSizing) -> taffy::BoxSizing {
    match sizing {
        BoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
        BoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
    }
}

fn convert_flex_wrap(wrap: &FlexWrap) -> taffy::FlexWrap {
    match wrap {
        FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
        FlexWrap::Wrap => taffy::FlexWrap::Wrap,
        FlexWrap::WrapReverse => taffy::FlexWrap::WrapReverse,
    }
}

/// The used overflow of both axes, as taffy states them.
///
/// `auto` reaches taffy as `scroll`: both make the box a scroll container
/// whose automatic minimum size is zero, and the gutter taffy reserves for a
/// scrollbar is `scrollbar_width`, which is zero until a scrollbar is drawn.
fn convert_overflow(overflow: OverflowAxes) -> taffy::Point<taffy::Overflow> {
    taffy::Point {
        x: convert_overflow_axis(overflow.x),
        y: convert_overflow_axis(overflow.y),
    }
}

fn convert_overflow_axis(overflow: Overflow) -> taffy::Overflow {
    match overflow {
        Overflow::Visible => taffy::Overflow::Visible,
        Overflow::Clip => taffy::Overflow::Clip,
        Overflow::Hidden => taffy::Overflow::Hidden,
        Overflow::Scroll | Overflow::Auto => taffy::Overflow::Scroll,
    }
}

/// The min and max sizing pair a single track resolves to. Explicit and
/// implicit tracks share it: `grid-template-*` wraps it in a template
/// component, `grid-auto-*` hands it to taffy as-is.
fn convert_track_sizing(track: &TrackSize) -> taffy::TrackSizingFunction {
    convert_track_sizing_with(track, &|_| taffy::MaxTrackSizingFunction::fit_content_percent(1.0))
}

/// Template tracks and optional per-line name vectors for taffy.
fn convert_track_list<S: taffy::CheapCloneStr>(
    components: &[TrackComponent],
) -> (Vec<taffy::GridTemplateComponent<S>>, Vec<Vec<S>>) {
    convert_track_list_with(components, |_| taffy::MaxTrackSizingFunction::fit_content_percent(1.0))
}

fn convert_grid_areas<S: taffy::CheapCloneStr>(areas: &GridTemplateAreas) -> Option<taffy::GridTemplateAreas<S>> {
    let first = areas.0.first()?;
    let mut bounds: std::collections::BTreeMap<&str, (usize, usize, usize, usize)> = std::collections::BTreeMap::new();
    for (r, row) in areas.0.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(name) = cell.as_deref() {
                let entry = bounds.entry(name).or_insert((r, r, c, c));
                entry.0 = entry.0.min(r);
                entry.1 = entry.1.max(r);
                entry.2 = entry.2.min(c);
                entry.3 = entry.3.max(c);
            }
        }
    }
    let items = bounds
        .into_iter()
        .map(|(name, (r0, r1, c0, c1))| taffy::GridTemplateArea {
            name: S::from(name),
            row_start: (r0 + 1) as u16,
            row_end: (r1 + 2) as u16,
            column_start: (c0 + 1) as u16,
            column_end: (c1 + 2) as u16,
        })
        .collect();
    Some(taffy::GridTemplateAreas {
        areas: items,
        row_count: areas.0.len() as u16,
        column_count: first.len() as u16,
    })
}

fn convert_grid_edge(edge: &GridEdge, legacy: Option<i16>) -> taffy::GridPlacement {
    match edge {
        GridEdge::Auto => match legacy {
            Some(i) => taffy::GridPlacement::from_line_index(i),
            None => taffy::GridPlacement::Auto,
        },
        GridEdge::Line(index) => taffy::GridPlacement::from_line_index(*index),
        GridEdge::Span(span) => taffy::GridPlacement::Span(*span),
        GridEdge::Named(name) => taffy::GridPlacement::NamedLine(name.as_str().into(), 0),
        GridEdge::NamedLine { index, name } => taffy::GridPlacement::NamedLine(name.as_str().into(), *index),
        GridEdge::NamedSpan { count, name } => taffy::GridPlacement::NamedSpan(name.as_str().into(), *count),
    }
}

/// One axis of a grid item's placement. An `auto` edge is what hands the item
/// to automatic placement, so it must reach taffy as `Auto` and not as some
/// stand-in line number.
fn convert_grid_placement(line: &GridLine, spec: &GridPlacementSpec) -> taffy::Line<taffy::GridPlacement> {
    taffy::Line {
        start: convert_grid_edge(&spec.start, line.start),
        end: convert_grid_edge(&spec.end, line.end),
    }
}

fn convert_grid_auto_flow(flow: &GridAutoFlow) -> taffy::GridAutoFlow {
    match flow {
        GridAutoFlow::Row => taffy::GridAutoFlow::Row,
        GridAutoFlow::Column => taffy::GridAutoFlow::Column,
        GridAutoFlow::RowDense => taffy::GridAutoFlow::RowDense,
        GridAutoFlow::ColumnDense => taffy::GridAutoFlow::ColumnDense,
    }
}

pub fn establishes_fixed_containing_block(style: &ComputedStyle) -> bool {
    !style.transform.is_none()
        || style.translate != acacia_ui_style::transform::Translate::default()
        || style.scale != acacia_ui_style::transform::Scale::default()
        || style.rotate != acacia_ui_style::Angle::ZERO
        || !matches!(style.perspective, acacia_ui_style::transform::Perspective::None)
        || !style.filter.is_none()
        || !style.backdrop_filter.is_none()
}

pub fn computed_to_taffy(style: &ComputedStyle) -> LayoutStyle {
    computed_to_taffy_for_element(style, false)
}

/// Thickness in pixels of the scrollbar, read from the box's `scrollbar-width`.
pub fn scrollbar_bar_thickness(style: &ComputedStyle) -> f32 {
    match style.scrollbar_width {
        ScrollbarWidth::Auto => DEFAULT_SCROLLBAR_WIDTH,
        ScrollbarWidth::Thin => THIN_SCROLLBAR_WIDTH,
        ScrollbarWidth::None => 0.0,
    }
}

pub fn computed_to_taffy_for_element(style: &ComputedStyle, is_replaced: bool) -> LayoutStyle {
    let non_replaced_inline = style.display == Display::Inline
        && !is_replaced
        && style.float == Float::None
        && !matches!(style.position, Position::Absolute | Position::Fixed);
    let (grid_template_columns, grid_template_column_names) = convert_track_list(&style.grid_template_columns);
    let (grid_template_rows, grid_template_row_names) = convert_track_list(&style.grid_template_rows);
    let overflow = if non_replaced_inline {
        OverflowAxes::used(Overflow::Visible, Overflow::Visible)
    } else {
        style.overflow()
    };
    let bar_thickness = scrollbar_bar_thickness(style);
    let scrollbar_width = if non_replaced_inline {
        0.0
    } else {
        match style.scrollbar_gutter {
            ScrollbarGutter::Auto => 0.0,
            ScrollbarGutter::Stable | ScrollbarGutter::StableBothEdges => bar_thickness,
        }
    };
    let mut padding = style.padding.clone();
    let mut width = style.width;
    let mut start_extra_gutter = 0.0;
    if style.scrollbar_gutter == ScrollbarGutter::StableBothEdges && scrollbar_width > 0.0 && overflow.y.scrolls() {
        let start_edge = if style.direction == Direction::Rtl {
            &mut padding.right
        } else {
            &mut padding.left
        };
        match start_edge {
            LengthPercentage::Px(value) => {
                *start_edge = LengthPercentage::Px(*value + scrollbar_width);
                // In content-box sizing, Taffy keeps the outer border-box unchanged for its built-in
                // `scrollbar_width` gutter on the inline-end edge, whereas extra inline-start padding
                // would expand `box_sizing_adjustment`. Trim an explicit `Px` width symmetrically.
                if style.box_sizing == BoxSizing::ContentBox
                    && let LengthPercentageAuto::Px(w) = width
                {
                    width = LengthPercentageAuto::Px((w - scrollbar_width).max(0.0));
                }
            }
            LengthPercentage::Calc(_) => {
                start_extra_gutter = scrollbar_width;
            }
            LengthPercentage::Percent(_) => {}
        }
    }

    let (flex_basis, calc_flex_basis) = convert_dimension_slot(&style.flex_basis);
    let (taffy_width, calc_width) = if non_replaced_inline {
        (taffy::Dimension::auto(), None)
    } else {
        convert_dimension_slot(&width)
    };
    let (taffy_height, calc_height) = if non_replaced_inline {
        (taffy::Dimension::auto(), None)
    } else {
        convert_dimension_slot(&style.height)
    };
    let (min_width, calc_min_width) = if non_replaced_inline {
        (taffy::LengthPercentageAuto::auto(), None)
    } else {
        convert_limit_slot(&style.min_width)
    };
    let (min_height, calc_min_height) = if non_replaced_inline {
        (taffy::LengthPercentageAuto::auto(), None)
    } else {
        convert_limit_slot(&style.min_height)
    };
    let (max_width, calc_max_width) = if non_replaced_inline {
        (taffy::LengthPercentageAuto::auto(), None)
    } else {
        convert_limit_slot(&style.max_width)
    };
    let (max_height, calc_max_height) = if non_replaced_inline {
        (taffy::LengthPercentageAuto::auto(), None)
    } else {
        convert_limit_slot(&style.max_height)
    };
    let (mut taffy_margin, mut calc_margin) =
        convert_sides_lpa_slots(&style.margin, taffy::LengthPercentageAuto::length(0.0));
    if non_replaced_inline {
        taffy_margin.top = taffy::LengthPercentageAuto::length(0.0);
        taffy_margin.bottom = taffy::LengthPercentageAuto::length(0.0);
        calc_margin.top = None;
        calc_margin.bottom = None;
    }
    let (mut taffy_padding, calc_padding_ids) = convert_sides_lp_slots(&padding);
    let effective_border = Sides {
        top: if style.border_style.top.draws() {
            style.border_width.top
        } else {
            LengthPercentage::Px(0.0)
        },
        right: if style.border_style.right.draws() {
            style.border_width.right
        } else {
            LengthPercentage::Px(0.0)
        },
        bottom: if style.border_style.bottom.draws() {
            style.border_width.bottom
        } else {
            LengthPercentage::Px(0.0)
        },
        left: if style.border_style.left.draws() {
            style.border_width.left
        } else {
            LengthPercentage::Px(0.0)
        },
    };
    let (taffy_border, calc_border) = convert_sides_lp_slots(&effective_border);
    let (taffy_inset, calc_inset) = convert_sides_lpa_slots(&style.inset, taffy::LengthPercentageAuto::auto());
    let (column_gap, calc_column_gap) = convert_lp_slot(&style.column_gap);
    let (row_gap, calc_row_gap) = convert_lp_slot(&style.row_gap);

    let (left_extra, right_extra) = if style.direction == Direction::Rtl {
        (0.0, start_extra_gutter)
    } else {
        (start_extra_gutter, 0.0)
    };
    if calc_padding_ids.left.is_some() && left_extra > 0.0 {
        taffy_padding.left = taffy::LengthPercentage::length(left_extra);
    }
    if calc_padding_ids.right.is_some() && right_extra > 0.0 {
        taffy_padding.right = taffy::LengthPercentage::length(right_extra);
    }
    let calc_padding = taffy::Rect {
        left: calc_padding_ids.left.map(|id| (id, left_extra)),
        right: calc_padding_ids.right.map(|id| (id, right_extra)),
        top: calc_padding_ids.top.map(|id| (id, 0.0)),
        bottom: calc_padding_ids.bottom.map(|id| (id, 0.0)),
    };

    let is_column_flex = matches!(style.display, Display::Flex | Display::InlineFlex)
        && matches!(
            style.flex_direction,
            FlexDirection::Column | FlexDirection::ColumnReverse
        );
    let is_out_of_flow = matches!(style.position, Position::Absolute | Position::Fixed);

    let taffy_style = taffy::Style {
        display: convert_display(&style.display, is_replaced),
        // A table sizes itself from its columns rather than stretching to
        // its containing block (CSS 2.1 §17.5.2).
        item_is_table: matches!(style.display, Display::Table | Display::InlineTable),
        item_is_replaced: is_replaced,
        direction: convert_direction(style.direction),
        overflow: convert_overflow(overflow),
        scrollbar_width,

        flex_direction: if style.display == Display::TableRow {
            taffy::FlexDirection::Row
        } else {
            convert_flex_direction(&style.flex_direction)
        },
        flex_wrap: convert_flex_wrap(&style.flex_wrap),
        justify_content: convert_justify_content(&style.justify_content, style.direction, !is_column_flex),
        justify_items: convert_align_items(&style.justify_items, style.direction, true, true),
        justify_self: style
            .justify_self
            .as_ref()
            .map(|ai| convert_align_items(ai, style.direction, true, true)),
        align_items: convert_align_items(&style.align_items, style.direction, is_column_flex, is_column_flex),
        align_self: style
            .align_self
            .as_ref()
            .map(|ai| convert_align_items(ai, style.direction, false, is_out_of_flow)),
        align_content: if non_replaced_inline {
            taffy::AlignContent::NORMAL
        } else {
            convert_align_content(&style.align_content)
        },

        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis,

        size: taffy::Size {
            width: taffy_width,
            height: taffy_height,
        },
        // 0.14 narrowed min_size/max_size from `Dimension` to
        // `LengthPercentageAuto`; px/percent/auto map across unchanged.
        min_size: taffy::Size {
            width: min_width,
            height: min_height,
        },
        max_size: taffy::Size {
            width: max_width,
            height: max_height,
        },
        box_sizing: convert_box_sizing(&style.box_sizing),
        // Already reduced to one width-to-height number by the grammar, and
        // `auto` is the same absence of a ratio taffy spells `None`.
        aspect_ratio: if non_replaced_inline { None } else { style.aspect_ratio },

        margin: taffy_margin,
        padding: taffy_padding,
        border: taffy_border,

        // Taffy's gap size is (inline, block): its width is the space between
        // columns and its height the space between rows, so each axis longhand
        // maps to exactly one taffy field.
        gap: taffy::Size {
            width: column_gap,
            height: row_gap,
        },

        grid_template_columns,
        grid_template_rows,
        grid_template_column_names,
        grid_template_row_names,
        grid_template_areas: convert_grid_areas(&style.grid_template_areas),
        // taffy cycles these lists over the tracks a grid creates outside its
        // template, exactly as CSS does. The cascade guarantees at least one
        // entry, so an empty list never reaches taffy's own `auto` fallback and
        // the authored value is the only thing deciding an implicit track.
        grid_auto_columns: style.grid_auto_columns.iter().map(convert_track_sizing).collect(),
        grid_auto_rows: style.grid_auto_rows.iter().map(convert_track_sizing).collect(),
        grid_column: convert_grid_placement(&style.grid_column, &style.grid_column_placement),
        grid_row: convert_grid_placement(&style.grid_row, &style.grid_row_placement),
        // Only the geometry of a box moves with the flow. Paint and hit testing
        // walk the document, so a densely packed item still paints and tests in
        // the order it was authored in.
        grid_auto_flow: convert_grid_auto_flow(&style.grid_auto_flow),

        float: convert_float(style.float),
        clear: convert_clear(style.clear),

        position: match style.position {
            Position::Static => taffy::Position::Static,
            Position::Relative => taffy::Position::Relative,
            Position::Absolute => taffy::Position::Absolute,
            Position::Fixed => taffy::Position::Fixed,
            Position::Sticky => taffy::Position::Sticky,
        },
        inset: taffy_inset,

        ..Default::default()
    };

    let node_calc = NodeCalc {
        width: calc_width,
        height: calc_height,
        flex_basis: calc_flex_basis,
        min_width: calc_min_width,
        min_height: calc_min_height,
        max_width: calc_max_width,
        max_height: calc_max_height,
        margin: calc_margin,
        padding: calc_padding,
        border: calc_border,
        inset: calc_inset,
        anchored: taffy::Rect::default(),
        anchored_sizes: AnchoredSizes::default(),
        column_gap: calc_column_gap,
        row_gap: calc_row_gap,
        grid_template_columns: components_have_calc(&style.grid_template_columns)
            .then(|| style.grid_template_columns.clone()),
        grid_template_rows: components_have_calc(&style.grid_template_rows).then(|| style.grid_template_rows.clone()),
        grid_auto_columns: tracks_have_calc(&style.grid_auto_columns).then(|| style.grid_auto_columns.clone()),
        grid_auto_rows: tracks_have_calc(&style.grid_auto_rows).then(|| style.grid_auto_rows.clone()),
    };

    LayoutStyle::with_calc(taffy_style, node_calc)
}

#[cfg(test)]
#[path = "tests/convert.rs"]
mod tests;
