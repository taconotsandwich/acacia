use acacia_ui_style::{
    AlignItems, ComputedStyle, Display, FlexDirection, FlexWrap, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Overflow, Position, Sides, TrackSize,
};
use taffy::prelude::TaffyGridLine;

fn convert_lpa(value: &LengthPercentageAuto) -> taffy::LengthPercentageAuto {
    match value {
        LengthPercentageAuto::Px(v) => taffy::LengthPercentageAuto::Length(*v),
        LengthPercentageAuto::Percent(v) => taffy::LengthPercentageAuto::Percent(*v / 100.0),
        LengthPercentageAuto::Auto => taffy::LengthPercentageAuto::Auto,
    }
}

fn convert_lp(value: &LengthPercentage) -> taffy::LengthPercentage {
    match value {
        LengthPercentage::Px(v) => taffy::LengthPercentage::Length(*v),
        LengthPercentage::Percent(v) => taffy::LengthPercentage::Percent(*v / 100.0),
    }
}

fn convert_dimension(value: &LengthPercentageAuto) -> taffy::Dimension {
    match value {
        LengthPercentageAuto::Px(v) => taffy::Dimension::Length(*v),
        LengthPercentageAuto::Percent(v) => taffy::Dimension::Percent(*v / 100.0),
        LengthPercentageAuto::Auto => taffy::Dimension::Auto,
    }
}

fn convert_margin_side(value: &LengthPercentageAuto) -> taffy::LengthPercentageAuto {
    convert_lpa(value)
}

fn convert_padding_side(value: &LengthPercentage) -> taffy::LengthPercentage {
    convert_lp(value)
}

fn convert_sides_lpa(
    sides: &Sides<LengthPercentageAuto>,
) -> taffy::Rect<taffy::LengthPercentageAuto> {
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

fn convert_display(display: &Display) -> taffy::Display {
    match display {
        Display::Flex => taffy::Display::Flex,
        Display::Grid => taffy::Display::Grid,
        Display::Block => taffy::Display::Block,
        Display::None => taffy::Display::None,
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

fn convert_justify_content(jc: &JustifyContent) -> Option<taffy::JustifyContent> {
    Some(match jc {
        JustifyContent::FlexStart => taffy::JustifyContent::FlexStart,
        JustifyContent::FlexEnd => taffy::JustifyContent::FlexEnd,
        JustifyContent::Center => taffy::JustifyContent::Center,
        JustifyContent::SpaceBetween => taffy::JustifyContent::SpaceBetween,
        JustifyContent::SpaceAround => taffy::JustifyContent::SpaceAround,
        JustifyContent::SpaceEvenly => taffy::JustifyContent::SpaceEvenly,
    })
}

fn convert_align_items(ai: &AlignItems) -> Option<taffy::AlignItems> {
    Some(match ai {
        AlignItems::FlexStart => taffy::AlignItems::FlexStart,
        AlignItems::FlexEnd => taffy::AlignItems::FlexEnd,
        AlignItems::Center => taffy::AlignItems::Center,
        AlignItems::Stretch => taffy::AlignItems::Stretch,
        AlignItems::Baseline => taffy::AlignItems::Baseline,
    })
}

fn convert_flex_wrap(wrap: &FlexWrap) -> taffy::FlexWrap {
    match wrap {
        FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
        FlexWrap::Wrap => taffy::FlexWrap::Wrap,
        FlexWrap::WrapReverse => taffy::FlexWrap::WrapReverse,
    }
}

fn convert_overflow(overflow: &Overflow) -> taffy::Point<taffy::Overflow> {
    let v = match overflow {
        Overflow::Visible => taffy::Overflow::Visible,
        Overflow::Hidden => taffy::Overflow::Hidden,
        Overflow::Scroll => taffy::Overflow::Scroll,
    };
    taffy::Point { x: v, y: v }
}

fn convert_track_size(track: &TrackSize) -> taffy::TrackSizingFunction {
    let nrtf = match track {
        TrackSize::Fr(v) => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::Auto,
            max: taffy::MaxTrackSizingFunction::Fraction(*v),
        },
        TrackSize::Px(v) => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::Fixed(taffy::LengthPercentage::Length(*v)),
            max: taffy::MaxTrackSizingFunction::Fixed(taffy::LengthPercentage::Length(*v)),
        },
        TrackSize::Percent(v) => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::Fixed(taffy::LengthPercentage::Percent(*v / 100.0)),
            max: taffy::MaxTrackSizingFunction::Fixed(taffy::LengthPercentage::Percent(*v / 100.0)),
        },
        TrackSize::MinContent => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::MinContent,
            max: taffy::MaxTrackSizingFunction::MinContent,
        },
        TrackSize::MaxContent => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::MinContent,
            max: taffy::MaxTrackSizingFunction::MaxContent,
        },
        TrackSize::Auto => taffy::NonRepeatedTrackSizingFunction {
            min: taffy::MinTrackSizingFunction::Auto,
            max: taffy::MaxTrackSizingFunction::Auto,
        },
    };
    taffy::TrackSizingFunction::Single(nrtf)
}

fn convert_grid_placement(start: i16, end: i16) -> taffy::Line<taffy::GridPlacement> {
    taffy::Line {
        start: taffy::GridPlacement::from_line_index(start),
        end: taffy::GridPlacement::from_line_index(end),
    }
}

pub fn computed_to_taffy(style: &ComputedStyle) -> taffy::Style {
    taffy::Style {
        display: convert_display(&style.display),
        overflow: convert_overflow(&style.overflow),

        flex_direction: convert_flex_direction(&style.flex_direction),
        flex_wrap: convert_flex_wrap(&style.flex_wrap),
        justify_content: convert_justify_content(&style.justify_content),
        align_items: convert_align_items(&style.align_items),
        align_self: style.align_self.as_ref().and_then(convert_align_items),

        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: convert_dimension(&style.flex_basis),

        size: taffy::Size {
            width: convert_dimension(&style.width),
            height: convert_dimension(&style.height),
        },
        min_size: taffy::Size {
            width: convert_dimension(&style.min_width),
            height: convert_dimension(&style.min_height),
        },
        max_size: taffy::Size {
            width: convert_dimension(&style.max_width),
            height: convert_dimension(&style.max_height),
        },

        margin: convert_sides_lpa(&style.margin),
        padding: convert_sides_lp(&style.padding),
        border: convert_sides_lp(&style.border_width),

        gap: taffy::Size {
            width: convert_lp(&style.gap),
            height: convert_lp(&style.gap),
        },

        grid_template_columns: style
            .grid_template_columns
            .iter()
            .map(convert_track_size)
            .collect(),
        grid_template_rows: style
            .grid_template_rows
            .iter()
            .map(convert_track_size)
            .collect(),
        grid_column: convert_grid_placement(style.grid_column.start, style.grid_column.end),
        grid_row: convert_grid_placement(style.grid_row.start, style.grid_row.end),

        position: match style.position {
            Position::Static => taffy::Position::Relative,
            Position::Relative => taffy::Position::Relative,
            Position::Absolute => taffy::Position::Absolute,
        },
        inset: convert_sides_lpa(&style.inset),

        ..Default::default()
    }
}
