use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{LengthPercentage, LengthPercentageAuto};

use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::geometry_cache::NodeGeometry;
use crate::mounted::MountedUIInstance;

pub const THICKNESS: f32 = 6.0;

pub fn is_split(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.tag(node) == "acacia-split-view"
}
pub fn axis(view: UITreeView<'_, '_>, node: Entity) -> usize {
    usize::from(view.value(node, "aria-orientation") == Some("vertical"))
}
pub fn expanded(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.value(node, "open") != Some("false")
}

pub fn panes(view: UITreeView<'_, '_>, owner: Entity) -> Option<[Entity; 2]> {
    let nodes = view
        .children(owner)
        .iter()
        .copied()
        .filter(|&node| view.is_element(node))
        .collect::<Vec<_>>();
    nodes.try_into().ok()
}

/// The declarations a pane of `owner` keeps in its `style` attribute after
/// the authored ones: its share of the split, in pixels once layout has
/// settled it (`basis`), and what a collapsed first pane gives up.
fn pane_style(view: UITreeView<'_, '_>, owner: Entity, pane: Entity, basis: Option<f32>) -> Option<String> {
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
pub(crate) fn sync_panes(world: &mut World, state: &mut MountedUIInstance, owner: Entity) {
    let styles: Vec<(Entity, String)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let Some(panes) = panes(view, owner) else {
            return;
        };
        panes
            .into_iter()
            .filter_map(|pane| Some((pane, pane_style(view, owner, pane, None)?)))
            .collect()
    };
    for (pane, css) in styles {
        state.write_engine_style(world, pane, &css);
    }
}

fn resolve(length: LengthPercentageAuto, extent: f32, auto: f32) -> f32 {
    length.resolve_definite(extent).unwrap_or(auto)
}

fn gap_thickness(view: UITreeView<'_, '_>, owner: Entity, axis_size: f32) -> f32 {
    let style = view.style(owner);
    let gap = if axis(view, owner) == 0 {
        style.column_gap
    } else {
        style.row_gap
    };
    let resolved = gap.resolve(axis_size);
    if resolved.is_finite() && resolved > 0.0 {
        resolved
    } else {
        THICKNESS
    }
}

fn extent(view: UITreeView<'_, '_>, state: &MountedUIInstance, owner: Entity) -> Option<f32> {
    let id = view.taffy_node(owner)?;
    let (width, height) = state.layout_tree.content_box(id);
    let total = [width, height][axis(view, owner)];
    Some((total - gap_thickness(view, owner, total)).max(0.0))
}

pub fn range(world: &World, state: &MountedUIInstance, owner: Entity) -> (f32, f32) {
    let views = UIWorldViews::new(world);
    range_in(views.tree(state), state, owner)
}

fn range_in(view: UITreeView<'_, '_>, state: &MountedUIInstance, owner: Entity) -> (f32, f32) {
    let (mut min, mut max) = super::control_range(view, owner);
    min = min.clamp(0.0, 1.0);
    max = max.clamp(min, 1.0);
    if !expanded(view, owner) {
        return (min, max);
    }
    let Some(id) = view.taffy_node(owner) else {
        return (min, max);
    };
    let (width, height) = state.layout_tree.content_box(id);
    let ax = axis(view, owner);
    let total = [width, height][ax];
    let length = (total - gap_thickness(view, owner, total)).max(0.0);
    if length <= 0.0 {
        return (min, max);
    }
    let Some([first, second]) = panes(view, owner) else {
        return (min, max);
    };
    let bound = |node: Entity| {
        let s = view.style(node);
        if ax == 0 {
            (s.min_width, s.max_width)
        } else {
            (s.min_height, s.max_height)
        }
    };
    let (min_first, max_first) = bound(first);
    let (min_second, max_second) = bound(second);
    let first_extra = box_extra(view, state, owner, first);
    let second_extra = box_extra(view, state, owner, second);
    let low = ((resolve(min_first, total, 0.0) + first_extra) / length)
        .max(1.0 - (resolve(max_second, total, f32::INFINITY) + second_extra) / length);
    let high = ((resolve(max_first, total, f32::INFINITY) + first_extra) / length)
        .min(1.0 - (resolve(min_second, total, 0.0) + second_extra) / length);
    min = min.max(low).clamp(0.0, 1.0);
    max = max.min(high).clamp(min, 1.0);
    (min, max)
}

fn box_extra(view: UITreeView<'_, '_>, state: &MountedUIInstance, owner: Entity, pane: Entity) -> f32 {
    let style = view.style(pane);
    if style.box_sizing == acacia_ui_style::BoxSizing::BorderBox {
        return 0.0;
    }
    let width = view
        .taffy_node(owner)
        .map(|id| state.layout_tree.content_box(id).0)
        .unwrap_or(0.0);
    let resolve = |value: LengthPercentage| value.resolve(width);
    if axis(view, owner) == 0 {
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

pub fn set_value(world: &mut World, state: &mut MountedUIInstance, owner: Entity, wanted: f32) -> Option<f32> {
    if !wanted.is_finite() || !world.is_alive(owner) {
        return None;
    }
    let (min, max) = range(world, state, owner);
    let value = wanted.clamp(min, max);
    let formatted = acacia_ui_controls::format_canonical(value);
    let changed = state.set_value_slot(world, owner, "open", "true");
    let changed = state.set_value_slot(world, owner, "value", &formatted) || changed;
    changed.then_some(value)
}

pub(crate) fn value_changed(world: &mut World, state: &mut MountedUIInstance, owner: Entity, name: &str) {
    let is_split_view = {
        let views = UIWorldViews::new(world);
        is_split(views.tree(state), owner)
    };
    if !is_split_view || !matches!(name, "value" | "open" | "aria-orientation" | "min" | "max") {
        return;
    }
    sync_panes(world, state, owner);
    state.mark_dirty_slot(world, owner, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    let move_focus = state.focused_node.is_some_and(|focused| {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        !expanded(view, owner)
            && panes(view, owner).is_some_and(|[first, _]| crate::systems::focus::contains(view, first, focused))
    });
    if move_focus {
        crate::systems::focus::seat_focus(world, state, Some(owner), state.focus_modality);
    }
}

pub fn shown(view: UITreeView<'_, '_>, node: Entity) -> bool {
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
pub fn settle(world: &mut World, state: &mut MountedUIInstance) -> bool {
    let mut changed = false;
    let mut nodes = collect_pre_order(world, state.root()).into_iter();
    loop {
        let (owner, current, desired) = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            let Some(owner) = nodes.find(|&node| is_split(view, node)) else {
                break;
            };
            let current = super::control_value(view, owner);
            let (min, max) = range_in(view, state, owner);
            let desired = if expanded(view, owner) {
                current.clamp(min, max)
            } else {
                0.0
            };
            (owner, current, desired)
        };
        if (current - desired).abs() > 0.00001 {
            changed |= state.set_value_slot(world, owner, "value", &acacia_ui_controls::format_canonical(desired));
        }
        let pane_updates: Vec<(Entity, String)> = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            let Some(length) = extent(view, state, owner) else {
                continue;
            };
            let Some(panes) = panes(view, owner) else {
                continue;
            };
            panes
                .into_iter()
                .enumerate()
                .filter_map(|(index, pane)| {
                    let fraction = if index == 0 { desired } else { 1.0 - desired };
                    let basis = (length * fraction - box_extra(view, state, owner, pane)).max(0.0);
                    let held = view.style(pane);
                    if matches!(held.flex_basis, LengthPercentageAuto::Px(held) if (held - basis).abs() < 0.0001)
                        && held.flex_grow == 0.0
                        && held.flex_shrink == 0.0
                    {
                        return None;
                    }
                    Some((pane, pane_style(view, owner, pane, Some(basis))?))
                })
                .collect()
        };
        for (pane, css) in pane_updates {
            changed |= state.write_engine_style(world, pane, &css);
        }
    }
    changed
}

pub fn separator(view: UITreeView<'_, '_>, tree: &LayoutTree, owner: Entity, rect: Rect) -> Option<[f32; 4]> {
    let [first, second] = panes(view, owner)?;
    let (width, height) = tree.content_box(view.taffy_node(owner)?);
    let total = [width, height][axis(view, owner)];
    let thickness = gap_thickness(view, owner, total);
    let first = tree.layout(view.taffy_node(first)?);
    let second = tree.layout(view.taffy_node(second)?);
    Some(if axis(view, owner) == 0 {
        [
            rect.x() + first.x() + first.width(),
            rect.y() + second.y(),
            thickness,
            second.height(),
        ]
    } else {
        [
            rect.x() + second.x(),
            rect.y() + first.y() + first.height(),
            second.width(),
            thickness,
        ]
    })
}

pub fn append(
    view: UITreeView<'_, '_>,
    tree: &LayoutTree,
    owner: Entity,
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
