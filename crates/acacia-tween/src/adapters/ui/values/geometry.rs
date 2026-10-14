use super::*;

pub(super) fn own_size(state: &MountedUiInstance, index: u32, content: bool) -> Option<Vec2> {
    if content {
        let id = state.nodes[index as usize].taffy_node?;
        let (x, y) = state.layout_tree.content_box(id);
        Some(Vec2::new(x, y))
    } else {
        state.layout_size(index).map(Vec2::from)
    }
}
fn parent_size(state: &MountedUiInstance, index: u32) -> Option<Vec2> {
    match state.dom().nodes[index as usize].parent {
        Some(parent) => own_size(state, parent, true),
        None => state.last_layout_size.map(Vec2::from),
    }
}
fn basis(state: &MountedUiInstance, index: u32, property: &CssProperty) -> Option<f32> {
    use CssProperty::*;
    match property {
        RowGap(_) => Some(own_size(state, index, true)?.y),
        ColumnGap(_) => Some(own_size(state, index, true)?.x),
        BorderTopLeftRadius(_)
        | BorderTopRightRadius(_)
        | BorderBottomLeftRadius(_)
        | BorderBottomRightRadius(_)
        | BorderLeftWidth(_)
        | BorderRightWidth(_) => Some(own_size(state, index, false)?.x),
        BorderTopWidth(_) | BorderBottomWidth(_) => Some(own_size(state, index, false)?.y),
        Height(_) | MinHeight(_) | MaxHeight(_) | Top(_) | Bottom(_) => {
            Some(parent_size(state, index)?.y)
        }
        FlexBasis(_) => {
            let parent = state.dom().nodes[index as usize].parent?;
            let size = own_size(state, parent, true)?;
            Some(match state.style(parent).flex_direction {
                acacia_ui_style::FlexDirection::Column
                | acacia_ui_style::FlexDirection::ColumnReverse => size.y,
                _ => size.x,
            })
        }
        _ => Some(parent_size(state, index)?.x),
    }
}
pub(super) fn length(
    state: &MountedUiInstance,
    index: u32,
    property: &CssProperty,
    value: Length,
) -> Option<f32> {
    match value {
        Length::Px(v) => Some(v),
        Length::Percent(v) => Some(v * basis(state, index, property)? / 100.),
    }
}
pub(super) fn auto_length(
    state: &MountedUiInstance,
    index: u32,
    property: &CssProperty,
    value: Auto,
) -> Option<f32> {
    match value {
        Auto::Px(v) => Some(v),
        Auto::Percent(v) => length(state, index, property, Length::Percent(v)),
        Auto::Auto => {
            let content = state.style(index).box_sizing == acacia_ui_style::BoxSizing::ContentBox;
            let size = own_size(state, index, content)?;
            match property {
                CssProperty::Width(_) => Some(size.x),
                CssProperty::Height(_) => Some(size.y),
                _ => None,
            }
        }
    }
}
fn position_length(value: Length, size: Option<f32>) -> Option<f32> {
    match value {
        Length::Px(v) => Some(v),
        Length::Percent(0.) => Some(0.),
        Length::Percent(v) => Some(size? * v / 100.),
    }
}
pub(super) fn position(
    state: &MountedUiInstance,
    index: u32,
    parsed: &CssProperty,
) -> Option<Vec2> {
    let (x, y) = match *parsed {
        CssProperty::Translate(v) => (v.x, v.y),
        CssProperty::TransformOrigin(v) => (v.x, v.y),
        CssProperty::BackgroundPosition(v) | CssProperty::ObjectPosition(v) => {
            let pixel = |axis| match axis {
                acacia_ui_style::BackgroundPositionAxis::Offset(value)
                | acacia_ui_style::BackgroundPositionAxis::Start(value) => {
                    position_length(value, None)
                }
                acacia_ui_style::BackgroundPositionAxis::End(_) => None,
            };
            return Some(Vec2::new(pixel(v.x)?, pixel(v.y)?));
        }
        _ => return None,
    };
    let size = own_size(state, index, false);
    Some(Vec2::new(
        position_length(x, size.map(|v| v.x))?,
        position_length(y, size.map(|v| v.y))?,
    ))
}
