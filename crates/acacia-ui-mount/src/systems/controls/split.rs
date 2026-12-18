use crate::{
    geometry_cache::NodeGeometry,
    mounted::{MountedDom, MountedUIInstance},
};
use acacia_core::Rect;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{LengthPercentage, LengthPercentageAuto};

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

/// The declarations a pane of `owner` keeps in its `style` attribute after
/// the authored ones: its share of the split, in pixels once layout has
/// settled it (`basis`), and what a collapsed first pane gives up.
fn pane_style(view: MountedDom<'_>, owner: u32, pane: u32, basis: Option<f32>) -> Option<String> {
    let [first, _] = panes(view, owner)?;
    let is_first = pane == first;
    let ratio = super::control_value(view, owner);
    let mut css = match basis {
        Some(basis) => format!("flex-grow: 0; flex-shrink: 0; flex-basis: {basis}px; "),
        None => format!(
            "flex-grow: {}; flex-shrink: 1; flex-basis: 0px; ",
            if is_first { ratio } else { 1.0 - ratio }
        ),
    };
    css.push_str(&format!("margin: 0; order: {}; ", i32::from(!is_first)));
    let vertical = axis(view, owner) == 1;
    css.push_str(if vertical { "height: auto; " } else { "width: auto; " });
    if is_first && !expanded(view, owner) {
        css.push_str(if vertical {
            "min-height: 0; max-height: 0; "
        } else {
            "min-width: 0; max-width: 0; "
        });
        css.push_str("padding: 0; border-width: 0; visibility: hidden; overflow: hidden;");
    }
    Some(css)
}

/// Write each pane of the split `owner` its share, as the ratio the split
/// holds.
pub(crate) fn sync_panes(state: &mut MountedUIInstance, owner: u32) {
    let Some(panes) = panes(state.view(), owner) else {
        return;
    };
    for pane in panes {
        if let Some(css) = pane_style(state.view(), owner, pane, None) {
            state.write_engine_style(pane, &css);
        }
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
    sync_panes(state, owner);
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
            let held = state.style(pane);
            if matches!(held.flex_basis, LengthPercentageAuto::Px(held) if (held - basis).abs() < 0.0001)
                && held.flex_grow == 0.0
                && held.flex_shrink == 0.0
            {
                continue;
            }
            let Some(css) = pane_style(state.view(), owner, pane, Some(basis)) else {
                continue;
            };
            changed |= state.write_engine_style(pane, &css);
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
