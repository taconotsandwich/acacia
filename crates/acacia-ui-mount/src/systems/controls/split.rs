use crate::{
    geometry_cache::NodeGeometry,
    mounted::{MountedDom, MountedUIInstance},
};
use acacia_core::Rect;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{
    AlignItems, ComputedStyle, Display, FlexDirection, FlexWrap, LengthPercentage, LengthPercentageAuto, Overflow,
    Visibility,
};

pub const THICKNESS: f32 = 6.0;

pub fn is_split(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).tag == "acacia-split-view"
}
pub fn axis(view: MountedDom<'_>, node: u32) -> usize {
    usize::from(view.value(node, "aria-orientation") == Some("vertical"))
}
pub fn expanded(view: MountedDom<'_>, node: u32) -> bool {
    view.value(node, "open") != Some("false")
}

pub fn panes(view: MountedDom<'_>, owner: u32) -> Option<[u32; 2]> {
    let nodes = view
        .children(owner)
        .iter()
        .copied()
        .filter(|&node| view.node(node).is_element())
        .collect::<Vec<_>>();
    nodes.try_into().ok()
}

pub fn style(view: MountedDom<'_>, node: u32, computed: &mut ComputedStyle) {
    if is_split(view, node) {
        if computed.display != Display::None {
            computed.display = Display::Flex;
        }
        computed.flex_direction = if axis(view, node) == 0 {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        };
        computed.flex_wrap = FlexWrap::NoWrap;
        computed.align_items = AlignItems::Stretch;
        computed.row_gap = LengthPercentage::Px(THICKNESS);
        computed.column_gap = LengthPercentage::Px(THICKNESS);
        return;
    }
    let Some(owner) = view.parent(node).filter(|&parent| is_split(view, parent)) else {
        return;
    };
    let Some([first, _]) = panes(view, owner) else {
        return;
    };
    let ratio = super::control_value(view, owner);
    let first = node == first;
    computed.flex_grow = if first { ratio } else { 1.0 - ratio };
    computed.flex_shrink = 1.0;
    computed.flex_basis = LengthPercentageAuto::Px(0.0);
    computed.margin = acacia_ui_style::Sides {
        top: LengthPercentageAuto::Px(0.0),
        right: LengthPercentageAuto::Px(0.0),
        bottom: LengthPercentageAuto::Px(0.0),
        left: LengthPercentageAuto::Px(0.0),
    };
    computed.order = i32::from(!first);
    let zero = LengthPercentageAuto::Px(0.0);
    if axis(view, owner) == 0 {
        computed.width = LengthPercentageAuto::Auto;
        if computed.min_width == LengthPercentageAuto::Auto {
            computed.min_width = zero;
        }
    } else {
        computed.height = LengthPercentageAuto::Auto;
        if computed.min_height == LengthPercentageAuto::Auto {
            computed.min_height = zero;
        }
    }
    if first && !expanded(view, owner) {
        if axis(view, owner) == 0 {
            computed.min_width = zero;
            computed.max_width = zero;
        } else {
            computed.min_height = zero;
            computed.max_height = zero;
        }
        computed.padding = acacia_ui_style::Sides {
            top: LengthPercentage::Px(0.0),
            right: LengthPercentage::Px(0.0),
            bottom: LengthPercentage::Px(0.0),
            left: LengthPercentage::Px(0.0),
        };
        computed.border_width = computed.padding.clone();
        computed.visibility = Visibility::Hidden;
        computed.overflow_x = Overflow::Hidden;
        computed.overflow_y = Overflow::Hidden;
    }
}

fn resolve(length: LengthPercentageAuto, extent: f32, auto: f32) -> f32 {
    length.resolve_definite(extent).unwrap_or(auto)
}

fn extent(state: &MountedUIInstance, owner: u32) -> Option<f32> {
    let id = state.view().live_node(owner)?.state().taffy_node?;
    let (width, height) = state.layout_tree.content_box(id);
    Some(([width, height][axis(state.view(), owner)] - THICKNESS).max(0.0))
}

pub fn range(state: &MountedUIInstance, owner: u32) -> (f32, f32) {
    let (mut min, mut max) = super::control_range(state.view(), owner);
    min = min.clamp(0.0, 1.0);
    max = max.clamp(min, 1.0);
    if !expanded(state.view(), owner) {
        return (min, max);
    }
    let Some(length) = extent(state, owner).filter(|&length| length > 0.0) else {
        return (min, max);
    };
    let Some([first, second]) = panes(state.view(), owner) else {
        return (min, max);
    };
    let axis = axis(state.view(), owner);
    let bound = |node: u32| {
        let s = state.style(node);
        if axis == 0 {
            (s.min_width, s.max_width)
        } else {
            (s.min_height, s.max_height)
        }
    };
    let (min_first, max_first) = bound(first);
    let (min_second, max_second) = bound(second);
    let first_extra = box_extra(state, owner, first);
    let second_extra = box_extra(state, owner, second);
    let low = ((resolve(min_first, length + THICKNESS, 0.0) + first_extra) / length)
        .max(1.0 - (resolve(max_second, length + THICKNESS, f32::INFINITY) + second_extra) / length);
    let high = ((resolve(max_first, length + THICKNESS, f32::INFINITY) + first_extra) / length)
        .min(1.0 - (resolve(min_second, length + THICKNESS, 0.0) + second_extra) / length);
    min = min.max(low).clamp(0.0, 1.0);
    max = max.min(high).clamp(min, 1.0);
    (min, max)
}

fn box_extra(state: &MountedUIInstance, owner: u32, pane: u32) -> f32 {
    let style = state.style(pane);
    if style.box_sizing == acacia_ui_style::BoxSizing::BorderBox {
        return 0.0;
    }
    let width = state
        .view()
        .live_node(owner)
        .and_then(|live| live.state().taffy_node)
        .map(|id| state.layout_tree.content_box(id).0)
        .unwrap_or(0.0);
    let resolve = |value: LengthPercentage| value.resolve(width);
    if axis(state.view(), owner) == 0 {
        resolve(style.padding.left)
            + resolve(style.padding.right)
            + resolve(style.border_width.left)
            + resolve(style.border_width.right)
    } else {
        resolve(style.padding.top)
            + resolve(style.padding.bottom)
            + resolve(style.border_width.top)
            + resolve(style.border_width.bottom)
    }
}

pub fn set_value(state: &mut MountedUIInstance, owner: u32, wanted: f32) -> Option<f32> {
    if !wanted.is_finite() {
        return None;
    }
    let (min, max) = range(state, owner);
    let value = wanted.clamp(min, max);
    let formatted = acacia_ui_controls::format_canonical(value);
    let mut live = state.live_node_mut(owner)?;
    let changed = live.set_value("open", "true");
    let changed = live.set_value("value", &formatted) || changed;
    changed.then_some(value)
}

pub(crate) fn value_changed(state: &mut MountedUIInstance, owner: u32, name: &str) {
    if !is_split(state.view(), owner) || !matches!(name, "value" | "open" | "aria-orientation" | "min" | "max") {
        return;
    }
    if let Some(mut live) = state.live_node_mut(owner) {
        live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    }
    if !expanded(state.view(), owner)
        && let (Some([first, _]), Some(focused)) = (panes(state.view(), owner), state.focused_node)
        && crate::systems::focus::contains(state.view(), first, focused)
    {
        crate::systems::focus::seat_focus(state, Some(owner), state.focus_modality);
    }
}

pub fn shown(view: MountedDom<'_>, node: u32) -> bool {
    let mut current = node;
    while let Some(parent) = view.parent(current) {
        if is_split(view, parent)
            && !expanded(view, parent)
            && panes(view, parent).is_some_and(|[first, _]| first == current)
        {
            return false;
        }
        current = parent;
    }
    true
}

// A resized container may narrow the legal ratio. Resolve that one value
// before the layout pass finishes so callers and separator geometry agree.
pub fn settle(state: &mut MountedUIInstance) -> bool {
    let mut changed = false;
    let mut cursor = 0u32;
    while let Some(owner) = state.next_live_index(cursor) {
        cursor = owner + 1;
        if !is_split(state.view(), owner) {
            continue;
        }
        let current = super::control_value(state.view(), owner);
        let (min, max) = range(state, owner);
        let desired = if expanded(state.view(), owner) {
            current.clamp(min, max)
        } else {
            0.0
        };
        if (current - desired).abs() > 0.00001
            && let Some(mut live) = state.live_node_mut(owner)
        {
            changed |= live.set_value("value", &acacia_ui_controls::format_canonical(desired));
        }
        let Some(length) = extent(state, owner) else {
            continue;
        };
        let Some(panes) = panes(state.view(), owner) else {
            continue;
        };
        for (index, pane) in panes.into_iter().enumerate() {
            let fraction = if index == 0 { desired } else { 1.0 - desired };
            let basis = (length * fraction - box_extra(state, owner, pane)).max(0.0);
            let taffy_update = {
                let Some(mut live) = state.live_node_mut(pane) else {
                    continue;
                };
                let node = live.state_mut();
                let style = &mut node.computed_style;
                if matches!(style.flex_basis, LengthPercentageAuto::Px(held) if (held - basis).abs() < 0.0001)
                    && style.flex_grow == 0.0
                    && style.flex_shrink == 0.0
                {
                    continue;
                }
                style.flex_basis = LengthPercentageAuto::Px(basis);
                style.flex_grow = 0.0;
                style.flex_shrink = 0.0;
                let taffy_style = node
                    .taffy_node
                    .map(|id| (id, acacia_ui_layout::computed_to_taffy(style)));
                node.mark(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                taffy_style
            };
            if let Some((id, taffy_style)) = taffy_update {
                state.layout_tree.set_style(id, taffy_style);
            }
            changed = true;
        }
    }
    changed
}

pub fn separator(view: MountedDom<'_>, tree: &LayoutTree, owner: u32, rect: Rect) -> Option<[f32; 4]> {
    let [first, second] = panes(view, owner)?;
    let first = tree.layout(view.live_node(first)?.state().taffy_node?);
    let second = tree.layout(view.live_node(second)?.state().taffy_node?);
    Some(if axis(view, owner) == 0 {
        [
            rect.x + first.x + first.width,
            rect.y + second.y,
            THICKNESS,
            second.height,
        ]
    } else {
        [
            rect.x + second.x,
            rect.y + first.y + first.height,
            second.width,
            THICKNESS,
        ]
    })
}

pub fn append(
    view: MountedDom<'_>,
    tree: &LayoutTree,
    owner: u32,
    rect: Rect,
    opacity: f32,
    geometry: &mut NodeGeometry,
) {
    if !is_split(view, owner) || view.style(owner).appearance == acacia_ui_style::Appearance::None {
        return;
    }
    let Some([x, y, width, height]) = separator(view, tree, owner, rect) else {
        return;
    };
    let color = view.style(owner).color;
    geometry.control_rects.push(acacia_ui_paint::UIRectInstance::solid(
        [x, y],
        [width, height],
        crate::systems::geometry::linear_rgba(color, opacity * 0.35),
    ));
}
