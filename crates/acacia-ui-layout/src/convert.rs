use acacia_ui_style::{
    AlignContent, AlignItems, BoxSizing, Clear, ComputedStyle, Direction, Display, FlexDirection, FlexWrap, Float,
    GridAutoFlow, GridEdge, GridLine, GridPlacementSpec, GridTemplateAreas, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Overflow, OverflowAxes, Position, ScrollbarGutter, ScrollbarWidth, Sides, TrackBreadth,
    TrackComponent, TrackRepeat, TrackSize,
};
use taffy::prelude::TaffyGridLine;

pub const DEFAULT_SCROLLBAR_WIDTH: f32 = 12.0;
pub const THIN_SCROLLBAR_WIDTH: f32 = 6.0;

fn convert_lpa(value: &LengthPercentageAuto) -> taffy::LengthPercentageAuto {
    match value {
        LengthPercentageAuto::Px(v) => taffy::LengthPercentageAuto::length(*v),
        LengthPercentageAuto::Percent(v) => taffy::LengthPercentageAuto::percent(*v / 100.0),
        LengthPercentageAuto::Calc(id) => taffy::LengthPercentageAuto::calc(id.to_taffy_ptr()),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content => taffy::LengthPercentageAuto::auto(),
    }
}

fn convert_lp(value: &LengthPercentage) -> taffy::LengthPercentage {
    match value {
        LengthPercentage::Px(v) => taffy::LengthPercentage::length(*v),
        LengthPercentage::Percent(v) => taffy::LengthPercentage::percent(*v / 100.0),
        LengthPercentage::Calc(id) => taffy::LengthPercentage::calc(id.to_taffy_ptr()),
    }
}

fn convert_dimension(value: &LengthPercentageAuto) -> taffy::Dimension {
    match value {
        LengthPercentageAuto::Px(v) => taffy::Dimension::length(*v),
        LengthPercentageAuto::Percent(v) => taffy::Dimension::percent(*v / 100.0),
        LengthPercentageAuto::Calc(id) => taffy::Dimension::calc(id.to_taffy_ptr()),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content => taffy::Dimension::auto(),
    }
}

fn convert_margin_side(value: &LengthPercentageAuto) -> taffy::LengthPercentageAuto {
    convert_lpa(value)
}

fn convert_padding_side(value: &LengthPercentage) -> taffy::LengthPercentage {
    convert_lp(value)
}

fn convert_sides_lpa(sides: &Sides<LengthPercentageAuto>) -> taffy::Rect<taffy::LengthPercentageAuto> {
    taffy::Rect {
        left: convert_margin_side(&sides.left),
        right: convert_margin_side(&sides.right),
        top: convert_margin_side(&sides.top),
        bottom: convert_margin_side(&sides.bottom),
    }
}

fn convert_sides_lp(sides: &Sides<LengthPercentage>) -> taffy::Rect<taffy::LengthPercentage> {
    taffy::Rect {
        left: convert_padding_side(&sides.left),
        right: convert_padding_side(&sides.right),
        top: convert_padding_side(&sides.top),
        bottom: convert_padding_side(&sides.bottom),
    }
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

fn convert_display(display: &Display) -> taffy::Display {
    match display {
        Display::Flex | Display::InlineFlex | Display::TableRow => taffy::Display::Flex,
        Display::Grid | Display::InlineGrid => taffy::Display::Grid,
        Display::FlowRoot | Display::InlineBlock | Display::Table | Display::InlineTable | Display::TableCell => {
            taffy::Display::FlowRoot
        }
        Display::Block
        | Display::Inline
        | Display::ListItem
        | Display::TableHeaderGroup
        | Display::TableRowGroup
        | Display::TableFooterGroup => taffy::Display::Block,
        Display::None | Display::Contents => taffy::Display::None,
    }
}

fn convert_direction(dir: Direction) -> taffy::Direction {
    match dir {
        Direction::Rtl => taffy::Direction::Rtl,
        Direction::Ltr | Direction::Auto => taffy::Direction::Ltr,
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

fn convert_justify_content(jc: &JustifyContent) -> taffy::JustifyContent {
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
    }
}

fn convert_align_items(ai: &AlignItems) -> taffy::AlignItems {
    match ai {
        AlignItems::FlexStart => taffy::AlignItems::FLEX_START,
        AlignItems::FlexEnd => taffy::AlignItems::FLEX_END,
        AlignItems::Center => taffy::AlignItems::CENTER,
        AlignItems::Stretch => taffy::AlignItems::STRETCH,
        AlignItems::Baseline => taffy::AlignItems::BASELINE,
        AlignItems::Normal => taffy::AlignItems::NORMAL,
        AlignItems::Start => taffy::AlignItems::START,
        AlignItems::End => taffy::AlignItems::END,
        AlignItems::SelfStart => taffy::AlignItems::SELF_START,
        AlignItems::SelfEnd => taffy::AlignItems::SELF_END,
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
    let min = match track.min {
        TrackBreadth::Px(value) => taffy::MinTrackSizingFunction::length(value),
        TrackBreadth::Percent(value) => taffy::MinTrackSizingFunction::percent(value / 100.0),
        TrackBreadth::MinContent => taffy::MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => taffy::MinTrackSizingFunction::max_content(),
        TrackBreadth::Auto | TrackBreadth::Fr(_) | TrackBreadth::FitContent(_) => taffy::MinTrackSizingFunction::auto(),
    };
    let max = match track.max {
        TrackBreadth::Px(value) => taffy::MaxTrackSizingFunction::length(value),
        TrackBreadth::Percent(value) => taffy::MaxTrackSizingFunction::percent(value / 100.0),
        TrackBreadth::Fr(value) => taffy::MaxTrackSizingFunction::fr(value),
        TrackBreadth::MinContent => taffy::MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => taffy::MaxTrackSizingFunction::max_content(),
        TrackBreadth::Auto => taffy::MaxTrackSizingFunction::auto(),
        TrackBreadth::FitContent(LengthPercentage::Px(value)) => taffy::MaxTrackSizingFunction::fit_content_px(value),
        TrackBreadth::FitContent(LengthPercentage::Percent(value)) => {
            taffy::MaxTrackSizingFunction::fit_content_percent(value / 100.0)
        }
        TrackBreadth::FitContent(LengthPercentage::Calc(id)) => {
            taffy::MaxTrackSizingFunction::fit_content_calc(id.to_taffy_ptr())
        }
    };
    taffy::TrackSizingFunction { min, max }
}

/// Template tracks and optional per-line name vectors for taffy.
fn convert_track_list<S: taffy::CheapCloneStr>(
    components: &[TrackComponent],
) -> (Vec<taffy::GridTemplateComponent<S>>, Vec<Vec<S>>) {
    let mut tracks = Vec::new();
    let mut names = vec![Vec::new()];
    for component in components {
        match component {
            TrackComponent::LineNames(list) => {
                names
                    .last_mut()
                    .unwrap()
                    .extend(list.iter().map(|name| S::from(name.as_str())));
            }
            TrackComponent::Single(track) => {
                tracks.push(taffy::GridTemplateComponent::Single(convert_track_sizing(track)));
                names.push(Vec::new());
            }
            TrackComponent::Repeat { count, tracks: rep } => {
                tracks.push(taffy::GridTemplateComponent::Repeat(taffy::GridTemplateRepetition {
                    count: match count {
                        TrackRepeat::Count(count) => taffy::RepetitionCount::Count(*count),
                        TrackRepeat::AutoFill => taffy::RepetitionCount::AutoFill,
                        TrackRepeat::AutoFit => taffy::RepetitionCount::AutoFit,
                    },
                    tracks: rep.iter().map(convert_track_sizing).collect(),
                    line_names: Vec::new(),
                }));
                names.push(Vec::new());
            }
        }
    }
    if names.iter().all(Vec::is_empty) {
        names.clear();
    }
    (tracks, names)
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

/// One axis of a grid item's placement. An `auto` edge is what hands the item
/// to automatic placement, so it must reach taffy as `Auto` and not as some
/// stand-in line number.
fn convert_grid_placement(line: &GridLine, spec: &GridPlacementSpec) -> taffy::Line<taffy::GridPlacement> {
    if spec.start == GridEdge::Auto && spec.end == GridEdge::Auto {
        let edge = |index: Option<i16>| match index {
            Some(i) => taffy::GridPlacement::from_line_index(i),
            None => taffy::GridPlacement::Auto,
        };
        return taffy::Line {
            start: edge(line.start),
            end: edge(line.end),
        };
    }
    let edge = |e: &GridEdge| match e {
        GridEdge::Auto => taffy::GridPlacement::Auto,
        GridEdge::Line(index) => taffy::GridPlacement::from_line_index(*index),
        GridEdge::Span(span) => taffy::GridPlacement::Span(*span),
        GridEdge::Named(name) => taffy::GridPlacement::NamedLine(name.as_str().into(), 0),
        GridEdge::NamedLine { index, name } => taffy::GridPlacement::NamedLine(name.as_str().into(), *index),
        GridEdge::NamedSpan { count, name } => taffy::GridPlacement::NamedSpan(name.as_str().into(), *count),
    };
    taffy::Line {
        start: edge(&spec.start),
        end: edge(&spec.end),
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

pub fn computed_to_taffy(style: &ComputedStyle) -> taffy::Style {
    computed_to_taffy_for_element(style, false)
}

pub fn computed_to_taffy_for_element(style: &ComputedStyle, is_replaced: bool) -> taffy::Style {
    let (grid_template_columns, grid_template_column_names) = convert_track_list(&style.grid_template_columns);
    let (grid_template_rows, grid_template_row_names) = convert_track_list(&style.grid_template_rows);
    let overflow = style.overflow();
    let bar_thickness = match style.scrollbar_width {
        ScrollbarWidth::Auto => style.scrollbar.size.or(DEFAULT_SCROLLBAR_WIDTH).max(0.0),
        ScrollbarWidth::Thin => style.scrollbar.size.or(THIN_SCROLLBAR_WIDTH).max(0.0),
        ScrollbarWidth::None => 0.0,
    };
    let scrollbar_width = match style.scrollbar_gutter {
        ScrollbarGutter::Auto => 0.0,
        ScrollbarGutter::Stable | ScrollbarGutter::StableBothEdges => bar_thickness,
    };
    let mut padding = style.padding.clone();
    let mut width = style.width;
    if style.scrollbar_gutter == ScrollbarGutter::StableBothEdges && scrollbar_width > 0.0 && overflow.y.scrolls() {
        let start_edge = if style.direction == Direction::Rtl {
            &mut padding.right
        } else {
            &mut padding.left
        };
        if let LengthPercentage::Px(value) = start_edge {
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
    }
    taffy::Style {
        display: convert_display(&style.display),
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
        justify_content: convert_justify_content(&style.justify_content),
        justify_items: convert_align_items(&style.justify_items),
        justify_self: style.justify_self.as_ref().map(convert_align_items),
        align_items: convert_align_items(&style.align_items),
        align_self: style.align_self.as_ref().map(convert_align_items),
        align_content: convert_align_content(&style.align_content),

        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: convert_dimension(&style.flex_basis),

        size: taffy::Size {
            width: convert_dimension(&width),
            height: convert_dimension(&style.height),
        },
        // 0.14 narrowed min_size/max_size from `Dimension` to
        // `LengthPercentageAuto`; px/percent/auto map across unchanged.
        min_size: taffy::Size {
            width: convert_lpa(&style.min_width),
            height: convert_lpa(&style.min_height),
        },
        max_size: taffy::Size {
            width: convert_lpa(&style.max_width),
            height: convert_lpa(&style.max_height),
        },
        box_sizing: convert_box_sizing(&style.box_sizing),
        // Already reduced to one width-to-height number by the grammar, and
        // `auto` is the same absence of a ratio taffy spells `None`.
        aspect_ratio: style.aspect_ratio,

        margin: convert_sides_lpa(&style.margin),
        padding: convert_sides_lp(&padding),
        border: convert_sides_lp(&style.border_width),

        // Taffy's gap size is (inline, block): its width is the space between
        // columns and its height the space between rows, so each axis longhand
        // maps to exactly one taffy field.
        gap: taffy::Size {
            width: convert_lp(&style.column_gap),
            height: convert_lp(&style.row_gap),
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
        inset: convert_sides_lpa(&style.inset),

        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::computed_to_taffy;
    use acacia_ui_style::{
        AlignContent, AlignItems, ComputedStyle, GridEdge, GridPlacementSpec, GridTemplateAreas, JustifyContent,
        LengthPercentageAuto, TrackBreadth, TrackComponent, TrackSize,
    };
    use taffy::prelude::TaffyMaxContent;

    #[test]
    fn converts_grid_areas_spans_named_lines_and_alignment() {
        let mut style = ComputedStyle {
            justify_content: JustifyContent::Start,
            justify_items: AlignItems::SelfEnd,
            justify_self: Some(AlignItems::SelfStart),
            align_items: AlignItems::Normal,
            align_content: AlignContent::End,
            max_width: LengthPercentageAuto::None,
            min_width: LengthPercentageAuto::MinContent,
            flex_basis: LengthPercentageAuto::Content,
            grid_template_columns: vec![
                TrackComponent::LineNames(vec![String::from("left")]),
                TrackComponent::Single(TrackSize::single(TrackBreadth::Px(100.0))),
                TrackComponent::LineNames(vec![String::from("right")]),
            ],
            grid_template_areas: GridTemplateAreas(vec![
                vec![Some(String::from("head")), Some(String::from("head"))],
                vec![None, Some(String::from("main"))],
            ]),
            grid_column_placement: GridPlacementSpec {
                start: GridEdge::Span(2),
                end: GridEdge::Named(String::from("right")),
            },
            ..Default::default()
        };
        style.grid_row_placement = GridPlacementSpec {
            start: GridEdge::Named(String::from("head")),
            end: GridEdge::Named(String::from("head")),
        };

        let taffy = computed_to_taffy(&style);
        assert_eq!(taffy.justify_content, taffy::JustifyContent::START);
        assert_eq!(taffy.justify_items, taffy::AlignItems::SELF_END);
        assert_eq!(taffy.justify_self, Some(taffy::AlignItems::SELF_START));
        assert_eq!(taffy.align_items, taffy::AlignItems::NORMAL);
        assert_eq!(taffy.align_content, taffy::AlignContent::END);
        assert_eq!(taffy.max_size.width, taffy::LengthPercentageAuto::auto());
        assert_eq!(taffy.min_size.width, taffy::LengthPercentageAuto::auto());
        assert_eq!(taffy.flex_basis, taffy::Dimension::auto());
        assert_eq!(taffy.grid_template_columns.len(), 1);
        assert_eq!(
            taffy
                .grid_template_column_names
                .iter()
                .map(|names| names.iter().map(String::as_str).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            vec![vec!["left"], vec!["right"]]
        );
        let areas = taffy.grid_template_areas.expect("grid areas");
        assert_eq!((areas.row_count, areas.column_count, areas.areas.len()), (2, 2, 2));
        assert_eq!(taffy.grid_column.start, taffy::GridPlacement::Span(2));
        assert_eq!(
            taffy.grid_column.end,
            taffy::GridPlacement::NamedLine("right".into(), 0)
        );
    }

    #[test]
    fn direction_rtl_maps_to_taffy_rtl_and_reverses_flex_row_order() {
        let mut tree: taffy::TaffyTree<()> = taffy::TaffyTree::new();
        let parent_style = ComputedStyle {
            display: acacia_ui_style::Display::Flex,
            direction: acacia_ui_style::Direction::Rtl,
            width: LengthPercentageAuto::Px(200.0),
            height: LengthPercentageAuto::Px(40.0),
            ..ComputedStyle::default()
        };
        let converted = computed_to_taffy(&parent_style);
        assert_eq!(converted.direction, taffy::Direction::Rtl);
        let c1 = tree
            .new_leaf(taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(50.0),
                    height: taffy::Dimension::length(20.0),
                },
                ..Default::default()
            })
            .unwrap();
        let c2 = tree
            .new_leaf(taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(70.0),
                    height: taffy::Dimension::length(20.0),
                },
                ..Default::default()
            })
            .unwrap();
        let root = tree.new_with_children(converted, &[c1, c2]).unwrap();
        tree.compute_layout(root, taffy::Size::MAX_CONTENT).unwrap();
        let l1 = tree.layout(c1).unwrap();
        let l2 = tree.layout(c2).unwrap();
        assert!(
            (l1.location.x - 150.0).abs() < 0.01,
            "expected c1 at x=150 in RTL, got {}",
            l1.location.x
        );
        assert!(
            (l2.location.x - 80.0).abs() < 0.01,
            "expected c2 at x=80 in RTL, got {}",
            l2.location.x
        );
    }
}
