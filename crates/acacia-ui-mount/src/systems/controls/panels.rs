use acacia_core::{Entity, Rect};
use acacia_ecs::World;
use acacia_events::entity_to_u64;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIActionPopup, UICommandError, UIEventId, UIEventPhase, UIFocusDirection,
    UIPopupReason,
};
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{Display, GeneratedContent, ListStyleType, PseudoElement, Visibility};

use crate::UIBindingValue;
use crate::action_events::UIActionSink;
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::geometry_cache::NodeGeometry;
use crate::mounted::{MountedSelection, MountedUIInstance, UISelectionKey};
use crate::systems::{UIActionSource, push_ui_event};

use super::{fill_rect, paint_color};

/// The side of the disclosure marker, in the marker's font size.
const MARKER_SIZE: f32 = 0.5;
/// The space between the marker and the summary's content, in the marker's
/// font size.
const MARKER_GAP: f32 = 0.25;

pub fn tabs_owner(view: UITreeView<'_, '_>, tab: Entity) -> Option<Entity> {
    view.parent(tab).filter(|&parent| view.tag(parent) == "acacia-tabs")
}

pub fn details_owner(view: UITreeView<'_, '_>, summary: Entity) -> Option<Entity> {
    view.parent(summary)
        .filter(|&parent| view.tag(parent) == "details" && details_summary(view, parent) == Some(summary))
}

/// The `summary` a `details` shows while closed: its first one.
pub(crate) fn details_summary(view: UITreeView<'_, '_>, details: Entity) -> Option<Entity> {
    view.children(details)
        .iter()
        .copied()
        .find(|&node| view.tag(node) == "summary")
}

pub fn tabs(view: UITreeView<'_, '_>, owner: Entity) -> Vec<Entity> {
    view.children(owner)
        .iter()
        .copied()
        .filter(|&node| view.tag(node) == "acacia-tab")
        .collect()
}

fn selected(view: UITreeView<'_, '_>, owner: Entity) -> Option<Entity> {
    let selection = view.selection(owner);
    let members = tabs(view, owner);
    selection
        .index
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| members.get(index).copied())
}

fn key(view: UITreeView<'_, '_>, tab: Entity) -> UISelectionKey {
    UISelectionKey::Text(view.value(tab, "value").unwrap_or_default().to_owned())
}

pub fn normalize(view: UITreeView<'_, '_>, owner: Entity, selection: MountedSelection) -> Option<MountedSelection> {
    if view.tag(owner) != "acacia-tabs" {
        return Some(selection);
    }
    let members = tabs(view, owner);
    if selection.index.is_none() && selection.keys.is_empty() {
        return Some(selection);
    }
    let position = if let Some(index) = selection.index {
        usize::try_from(index).ok().filter(|&index| index < members.len())?
    } else {
        if selection.keys.len() != 1 {
            return None;
        }
        members.iter().position(|&node| key(view, node) == selection.keys[0])?
    };
    Some(MountedSelection {
        index: Some(position as i64),
        keys: vec![key(view, members[position])],
    })
}

pub(crate) fn validate_selection(
    view: UITreeView<'_, '_>,
    owner: Entity,
    selection: &MountedSelection,
) -> Result<(), UICommandError> {
    normalize(view, owner, selection.clone())
        .map(|_| ())
        .ok_or(UICommandError::WrongValueKind)
}

pub fn initialize(world: &mut World, state: &mut MountedUIInstance) {
    let mut open_groups: Vec<String> = Vec::new();
    let owners: Vec<(Entity, String)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        view.pre_order()
            .map(|node| (node, view.tag(node)))
            .filter(|(_, tag)| matches!(*tag, "details" | "acacia-split-view" | "acacia-tabs"))
            .map(|(node, tag)| (node, tag.to_owned()))
            .collect()
    };
    for (owner, tag) in owners {
        match tag.as_str() {
            "details" => {
                let group = {
                    let views = UIWorldViews::new(world);
                    let view = views.tree(state);
                    expanded(view, owner)
                        .then(|| details_group_name(view, owner).map(str::to_owned))
                        .flatten()
                };
                if let Some(group) = group {
                    if open_groups.iter().any(|known| known == &group) {
                        set_expanded(world, state, owner, false);
                    } else {
                        open_groups.push(group);
                    }
                }
            }
            "acacia-split-view" => super::split::sync_panes(world, state, owner),
            "acacia-tabs" => {
                let initial_position = {
                    let views = UIWorldViews::new(world);
                    let view = views.tree(state);
                    let members = tabs(view, owner);
                    let initial = view
                        .value(owner, "value")
                        .and_then(|value| {
                            members
                                .iter()
                                .copied()
                                .find(|&tab| view.value(tab, "value") == Some(value))
                        })
                        .or_else(|| {
                            members
                                .iter()
                                .copied()
                                .find(|&tab| !super::is_within_disabled_control(view, tab))
                        });
                    initial.and_then(|tab| members.iter().position(|&node| node == tab))
                };
                if let Some(position) = initial_position {
                    state.set_selection_slot(
                        world,
                        owner,
                        MountedSelection {
                            index: Some(position as i64),
                            keys: Vec::new(),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    state.pending_details_toggles.clear();
}

/// The non-empty exclusive accordion group name on a `<details>`, if any.
fn details_group_name<'a>(view: UITreeView<'a, '_>, details: Entity) -> Option<&'a str> {
    view.value(details, "name").filter(|name| !name.is_empty())
}

/// Other live open `<details>` elements in the same tree sharing `group`.
fn other_open_in_group(view: UITreeView<'_, '_>, owner: Entity, group: &str) -> Vec<Entity> {
    view.pre_order()
        .filter(|&node| {
            node != owner
                && view.tag(node) == "details"
                && expanded(view, node)
                && details_group_name(view, node) == Some(group)
        })
        .collect()
}

pub fn is_selected(view: UITreeView<'_, '_>, node: Entity) -> Option<bool> {
    let owner = tabs_owner(view, node)?;
    if view.tag(node) == "acacia-tab" {
        return Some(selected(view, owner) == Some(node));
    }
    let chosen = selected(view, owner);
    Some(chosen.is_some_and(|tab| view.value(tab, "value") == view.value(node, "value")))
}

pub fn expanded(view: UITreeView<'_, '_>, owner: Entity) -> bool {
    view.value(owner, "open").is_some()
}

pub fn set_expanded(world: &mut World, state: &mut MountedUIInstance, owner: Entity, value: bool) -> bool {
    if !world.is_alive(owner) {
        return false;
    }
    let split = {
        let views = UIWorldViews::new(world);
        super::split::is_split(views.tree(state), owner)
    };
    match (value, split) {
        (true, _) => state.set_value_slot(world, owner, "open", "true"),
        (false, true) => state.set_value_slot(world, owner, "open", "false"),
        (false, false) => state.clear_value_slot(world, owner, "open"),
    }
}

/// Whether `node` is a panel of an `acacia-tabs` whose tab is not selected.
/// Such a panel reads as `hidden`, so the engine-element sheet needs no rule
/// for it and a browser showing the same markup hides it the same way.
pub(crate) fn is_unselected_panel(view: UITreeView<'_, '_>, node: Entity) -> bool {
    view.is_element(node)
        && view.tag(node) != "acacia-tab"
        && tabs_owner_of_child(view, node).is_some()
        && !is_selected(view, node).unwrap_or(false)
}

fn tabs_owner_of_child(view: UITreeView<'_, '_>, node: Entity) -> Option<Entity> {
    view.parent(node).filter(|&parent| view.tag(parent) == "acacia-tabs")
}

/// Whether the closed `details` or unselected tab panel above `node` hides
/// it from focus, semantics and labels. Styles read the panel's `hidden`
/// value and the `details` gate through [`details_shown`].
pub fn shown(view: UITreeView<'_, '_>, node: Entity) -> bool {
    details_shown(view, node) && !ancestors_and_self(view, node).any(|current| is_unselected_panel(view, current))
}

fn ancestors_and_self<'a, 'w>(view: UITreeView<'a, 'w>, node: Entity) -> impl Iterator<Item = Entity> + 'a {
    std::iter::successors(Some(node), move |&current| view.parent(current))
}

/// The `details` gate: the cascade turns a closed one into `display: none`
/// for layout and painting.
pub(crate) fn details_shown(view: UITreeView<'_, '_>, node: Entity) -> bool {
    let mut current = node;
    while let Some(parent) = view.parent(current) {
        if view.tag(parent) == "details"
            && details_summary(view, parent) != Some(current)
            && (!expanded(view, parent)
                || view
                    .part_style(parent, PseudoElement::DetailsContent)
                    .is_some_and(|style| style.display == Display::None))
        {
            return false;
        }
        current = parent;
    }
    true
}

pub(crate) fn selection_changed(world: &mut World, state: &mut MountedUIInstance, owner: Entity) {
    let (is_tabs, fallback) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if view.tag(owner) != "acacia-tabs" {
            (false, None)
        } else {
            (true, selected(view, owner))
        }
    };
    if !is_tabs {
        return;
    }
    state.mark_dirty_slot(world, owner, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    restore_hidden_focus(world, state, owner, fallback);
}

pub(crate) fn value_changed(
    world: &mut World,
    state: &mut MountedUIInstance,
    owner: Entity,
    name: &str,
    was_details_open: bool,
) {
    let tag = {
        let views = UIWorldViews::new(world);
        views.tree(state).tag(owner).to_owned()
    };
    match (tag.as_str(), name) {
        ("details", "open") => {
            let (now_open, summary, group) = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                (
                    expanded(view, owner),
                    details_summary(view, owner),
                    details_group_name(view, owner).map(str::to_owned),
                )
            };
            // The body's `::details-content` and the summary's marker are
            // drawn from the open state, so both restyle and repaint with it.
            state.mark_dirty_slot(
                world,
                owner,
                DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY | DirtyFlags::PAINT_DIRTY,
            );
            if let Some(summary) = summary {
                state.mark_dirty_slot(world, summary, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            restore_hidden_focus(world, state, owner, summary);
            if was_details_open != now_open {
                if now_open && let Some(group) = group {
                    let others = {
                        let views = UIWorldViews::new(world);
                        other_open_in_group(views.tree(state), owner, &group)
                    };
                    for other in others {
                        set_expanded(world, state, other, false);
                    }
                }
                state.pending_details_toggles.push((owner, now_open));
            }
        }
        ("details", "name") => {
            let close_self = {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                expanded(view, owner)
                    && details_group_name(view, owner)
                        .is_some_and(|group| !other_open_in_group(view, owner, group).is_empty())
            };
            if close_self {
                set_expanded(world, state, owner, false);
            }
        }
        ("acacia-tabs", "value") => {
            let selection = MountedSelection {
                index: None,
                keys: vec![UISelectionKey::Text(
                    state.value_at(world, owner, "value").unwrap_or_default(),
                )],
            };
            state.set_selection_slot(world, owner, selection);
        }
        _ => {}
    }
}

/// Publish every queued `<details>` `toggle` event (`UIEventId::Popup` `Start`
/// when opened, `End` when closed) in the order the state transitions happened.
pub fn flush_toggle_events(
    world: &World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
) {
    if state.pending_details_toggles.is_empty() {
        return;
    }
    let window = state.target_window;
    let toggles = std::mem::take(&mut state.pending_details_toggles);
    for (details, now_open) in toggles {
        if !world.is_alive(details) {
            continue;
        }
        let phase = if now_open {
            UIEventPhase::Start
        } else {
            UIEventPhase::End
        };
        let source = UIActionSource::new(world, state, details);
        let popup = entity_to_u64(source.node);
        push_ui_event(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            source,
            window,
            UIEventId::Popup.at(phase),
            modifiers,
            UIActionPayloadData::Popup(UIActionPopup {
                popup,
                reason: UIPopupReason::Programmatic,
            }),
        );
    }
}

fn restore_hidden_focus(world: &mut World, state: &mut MountedUIInstance, owner: Entity, fallback: Option<Entity>) {
    let Some(focused) = state.focused_node else {
        return;
    };
    let should_move = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        crate::systems::focus::contains(view, owner, focused) && !shown(view, focused)
    };
    if !should_move {
        return;
    }
    let fallback = fallback.filter(|&node| {
        let views = UIWorldViews::new(world);
        !super::is_within_disabled_control(views.tree(state), node)
    });
    crate::systems::focus::seat_focus(world, state, fallback, state.focus_modality);
}

pub fn invoke(world: &mut World, state: &mut MountedUIInstance, control: Entity) -> Option<(Entity, UIBindingValue)> {
    let (is_split, split_expanded, is_tab) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (
            super::split::is_split(view, control),
            super::split::expanded(view, control),
            view.tag(control) == "acacia-tab",
        )
    };
    if is_split {
        let expanded = !split_expanded;
        state.set_value_slot(world, control, "open", if expanded { "true" } else { "false" });
        let value = {
            let views = UIWorldViews::new(world);
            super::control_value(views.tree(state), control)
        };
        return Some((control, UIBindingValue::number(f64::from(value))));
    }
    if is_tab {
        let (owner, value) = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            (tabs_owner(view, control)?, key(view, control))
        };
        if !state.set_selection_slot(
            world,
            owner,
            MountedSelection {
                index: None,
                keys: vec![value.clone()],
            },
        ) {
            return None;
        }
        let UISelectionKey::Text(text) = value else {
            return None;
        };
        return Some((owner, UIBindingValue::text(text)));
    }
    let (owner, value) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let owner = details_owner(view, control)?;
        (owner, !expanded(view, owner))
    };
    set_expanded(world, state, owner, value);
    Some((owner, UIBindingValue::boolean(value)))
}

pub(crate) fn tab_stop(view: UITreeView<'_, '_>, node: Entity) -> bool {
    if view.tag(node) != "acacia-tab" {
        return true;
    }
    let Some(owner) = tabs_owner(view, node) else {
        return true;
    };
    let eligible = tabs(view, owner)
        .into_iter()
        .filter(|&node| crate::systems::focus::is_focusable(view, node))
        .collect::<Vec<_>>();
    selected(view, owner)
        .filter(|node| eligible.contains(node))
        .or_else(|| eligible.first().copied())
        == Some(node)
}

pub fn tab_step(view: UITreeView<'_, '_>, tab: Entity, direction: UIFocusDirection) -> Option<Entity> {
    let owner = tabs_owner(view, tab)?;
    let vertical = view.value(owner, "aria-orientation") == Some("vertical");
    let delta = match (vertical, direction) {
        (false, UIFocusDirection::Right) | (true, UIFocusDirection::Down) => 1,
        (false, UIFocusDirection::Left) | (true, UIFocusDirection::Up) => -1,
        _ => return None,
    };
    let members = tabs(view, owner)
        .into_iter()
        .filter(|&node| crate::systems::focus::is_focusable(view, node))
        .collect::<Vec<_>>();
    let index = members.iter().position(|&node| node == tab)?;
    let next = (index as isize + delta).rem_euclid(members.len() as isize) as usize;
    Some(members[next])
}

/// Append the disclosure marker of a `summary` its `details` owns: a triangle
/// pointing at the summary's content while the `details` is closed, and down
/// at its body while open, drawn in the start padding the UA sheet gives every
/// `summary`.
///
/// `summary::marker` styles it as a part: the marker takes its `color` and
/// `font-size`, and `content: none` hides it. `list-style-type: none` on the
/// summary hides it too.
pub(crate) fn append_marker(
    geo: &mut NodeGeometry,
    view: UITreeView<'_, '_>,
    summary: Entity,
    content: &Rect,
    opacity: f32,
) {
    let Some(details) = details_owner(view, summary) else {
        return;
    };
    let own = view.style(summary);
    if own.display != Display::ListItem || own.list_style_type == ListStyleType::None {
        return;
    }
    let style = view.part_style(summary, PseudoElement::Marker).unwrap_or(own);
    if matches!(style.content, GeneratedContent::None)
        || style.display == Display::None
        || style.visibility != Visibility::Visible
        || style.opacity <= 0.0
    {
        return;
    }
    let size = (style.font_size * MARKER_SIZE).round().max(4.0);
    let line = view.line_height(own, own.font_size);
    let left = content.x() - style.font_size * MARKER_GAP - size;
    let top = content.y() + ((line - size) * 0.5).round();
    let color = paint_color(
        [style.color.r(), style.color.g(), style.color.b(), style.color.a()],
        opacity * style.opacity,
    );
    let open = expanded(view, details);
    for row in 0..size as u32 {
        let along = (row as f32 + 0.5) / size;
        let (x, width) = if open {
            let width = size * (1.0 - along);
            (left + (size - width) * 0.5, width)
        } else {
            (left, size * (1.0 - (2.0 * along - 1.0).abs()))
        };
        geo.control_rects
            .push(fill_rect(x, top + row as f32, width, 1.0, color));
    }
}

/// Append the `background-color` `details::details-content` gives the body of
/// an open `details`: the part of its content box below its summary.
///
/// The body is no box of its own, so what it takes is what paints over that
/// area, drawn under the body's children.
pub fn append_details_content(
    view: UITreeView<'_, '_>,
    tree: &LayoutTree,
    details: Entity,
    rect: Rect,
    opacity: f32,
    geo: &mut NodeGeometry,
) {
    if view.tag(details) != "details" || !expanded(view, details) {
        return;
    }
    let Some(style) = view.part_style(details, PseudoElement::DetailsContent) else {
        return;
    };
    if style.display == Display::None || style.visibility != Visibility::Visible || style.opacity <= 0.0 {
        return;
    }
    let Some(node) = view.taffy_node(details) else {
        return;
    };
    let content = crate::systems::coordinates::content_rect(tree, node, rect);
    let top = details_summary(view, details)
        .and_then(|summary| view.taffy_node(summary))
        .map_or(content.y(), |summary| {
            let summary = tree.layout(summary);
            (rect.y() + summary.y() + summary.height()).max(content.y())
        });
    let height = content.y() + content.height() - top;
    let fill = style.background_color;
    if fill.a() <= 0.0 || content.width() <= 0.0 || height <= 0.0 {
        return;
    }
    geo.control_rects.push(fill_rect(
        content.x(),
        top,
        content.width(),
        height,
        paint_color([fill.r(), fill.g(), fill.b(), fill.a()], opacity * style.opacity),
    ));
}
