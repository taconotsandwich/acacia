use acacia_core::{Entity, Rect};
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIActionPopup, UICommandError, UIEventId, UIEventPhase, UIFocusDirection,
    UIPopupReason,
};
use acacia_ui_layout::{DirtyFlags, LayoutTree};
use acacia_ui_style::{Display, GeneratedContent, ListStyleType, PseudoElement, Visibility};

use crate::UIBindingValue;
use crate::action_events::UIActionSink;
use crate::geometry_cache::NodeGeometry;
use crate::mounted::{MountedDom, MountedSelection, MountedUIInstance, UISelectionKey};
use crate::systems::{UIActionSource, push_ui_event};

use super::{fill_rect, paint_color};

/// The side of the disclosure marker, in the marker's font size.
const MARKER_SIZE: f32 = 0.5;
/// The space between the marker and the summary's content, in the marker's
/// font size.
const MARKER_GAP: f32 = 0.25;

pub fn tabs_owner(view: MountedDom<'_>, tab: u32) -> Option<u32> {
    view.parent(tab)
        .filter(|&parent| view.node(parent).tag == "acacia-tabs")
}

pub fn details_owner(view: MountedDom<'_>, summary: u32) -> Option<u32> {
    view.parent(summary)
        .filter(|&parent| view.node(parent).tag == "details" && details_summary(view, parent) == Some(summary))
}

/// The `summary` a `details` shows while closed: its first one.
pub(crate) fn details_summary(view: MountedDom<'_>, details: u32) -> Option<u32> {
    view.children(details)
        .iter()
        .copied()
        .find(|&node| view.node(node).tag == "summary")
}

pub fn tabs(view: MountedDom<'_>, owner: u32) -> Vec<u32> {
    view.children(owner)
        .iter()
        .copied()
        .filter(|&node| view.node(node).tag == "acacia-tab")
        .collect()
}

fn selected(view: MountedDom<'_>, owner: u32) -> Option<u32> {
    let selection = view.selection(owner);
    let members = tabs(view, owner);
    selection
        .index
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| members.get(index).copied())
}

fn key(view: MountedDom<'_>, tab: u32) -> UISelectionKey {
    UISelectionKey::Text(view.value(tab, "value").unwrap_or_default().to_owned())
}

pub fn normalize(view: MountedDom<'_>, owner: u32, selection: MountedSelection) -> Option<MountedSelection> {
    if view.node(owner).tag != "acacia-tabs" {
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
    view: MountedDom<'_>,
    owner: u32,
    selection: &MountedSelection,
) -> Result<(), UICommandError> {
    normalize(view, owner, selection.clone())
        .map(|_| ())
        .ok_or(UICommandError::WrongValueKind)
}

pub fn initialize(state: &mut MountedUIInstance) {
    let mut open_groups: Vec<String> = Vec::new();
    let mut cursor = 0u32;
    while let Some(owner) = state.next_live_index(cursor) {
        cursor = owner + 1;
        match state.view().node(owner).tag.as_str() {
            "details" => {
                if expanded(state.view(), owner)
                    && let Some(group) = details_group_name(state.view(), owner)
                {
                    if open_groups.iter().any(|known| known == group) {
                        set_expanded(state, owner, false);
                    } else {
                        open_groups.push(group.to_owned());
                    }
                }
            }
            "acacia-split-view" => super::split::sync_panes(state, owner),
            "acacia-tabs" => {
                let members = tabs(state.view(), owner);
                let initial = state
                    .value_at(owner, "value")
                    .and_then(|value| {
                        members
                            .iter()
                            .copied()
                            .find(|&tab| state.value_at(tab, "value") == Some(value))
                    })
                    .or_else(|| {
                        members
                            .iter()
                            .copied()
                            .find(|&tab| !super::is_within_disabled_control(state.view(), tab))
                    });
                if let Some(tab) = initial {
                    let position = members.iter().position(|&node| node == tab).unwrap();
                    if let Some(mut live) = state.live_node_mut(owner) {
                        live.set_selection(MountedSelection {
                            index: Some(position as i64),
                            keys: Vec::new(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    state.pending_details_toggles.clear();
}

/// The non-empty exclusive accordion group name on a `<details>`, if any.
fn details_group_name(view: MountedDom<'_>, details: u32) -> Option<&str> {
    view.value(details, "name").filter(|name| !name.is_empty())
}

/// Other live open `<details>` elements in the same tree sharing `group`.
fn other_open_in_group(view: MountedDom<'_>, owner: u32, group: &str) -> Vec<u32> {
    view.live_nodes()
        .map(|live| live.index())
        .filter(|&node| {
            node != owner
                && view.node(node).tag == "details"
                && expanded(view, node)
                && details_group_name(view, node) == Some(group)
        })
        .collect()
}

pub fn is_selected(view: MountedDom<'_>, node: u32) -> Option<bool> {
    let owner = tabs_owner(view, node)?;
    if view.node(node).tag == "acacia-tab" {
        return Some(selected(view, owner) == Some(node));
    }
    let chosen = selected(view, owner);
    Some(chosen.is_some_and(|tab| view.value(tab, "value") == view.value(node, "value")))
}

pub fn expanded(view: MountedDom<'_>, owner: u32) -> bool {
    view.value(owner, "open").is_some()
}

pub fn set_expanded(state: &mut MountedUIInstance, owner: u32, value: bool) -> bool {
    let split = super::split::is_split(state.view(), owner);
    state.live_node_mut(owner).is_some_and(|mut live| match (value, split) {
        (true, _) => live.set_value("open", "true"),
        (false, true) => live.set_value("open", "false"),
        (false, false) => live.remove_value("open"),
    })
}

/// Whether `node` is a panel of an `acacia-tabs` whose tab is not selected.
/// Such a panel reads as `hidden`, so the engine-element sheet needs no rule
/// for it and a browser showing the same markup hides it the same way.
pub(crate) fn is_unselected_panel(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).is_element()
        && view.node(node).tag != "acacia-tab"
        && tabs_owner_of_child(view, node).is_some()
        && !is_selected(view, node).unwrap_or(false)
}

fn tabs_owner_of_child(view: MountedDom<'_>, node: u32) -> Option<u32> {
    view.parent(node)
        .filter(|&parent| view.node(parent).tag == "acacia-tabs")
}

/// Whether the closed `details` or unselected tab panel above `node` hides
/// it from focus, semantics and labels. Styles read the panel's `hidden`
/// value and the `details` gate through [`details_shown`].
pub fn shown(view: MountedDom<'_>, node: u32) -> bool {
    details_shown(view, node) && !ancestors_and_self(view, node).any(|current| is_unselected_panel(view, current))
}

fn ancestors_and_self(view: MountedDom<'_>, node: u32) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors(Some(node), move |&current| view.parent(current))
}

/// The `details` gate: the cascade turns a closed one into `display: none`
/// for layout and painting.
pub(crate) fn details_shown(view: MountedDom<'_>, node: u32) -> bool {
    let mut current = node;
    while let Some(parent) = view.parent(current) {
        if view.node(parent).tag == "details"
            && details_summary(view, parent) != Some(current)
            && (!expanded(view, parent)
                || view
                    .parts
                    .get(parent, PseudoElement::DetailsContent)
                    .is_some_and(|style| style.display == Display::None))
        {
            return false;
        }
        current = parent;
    }
    true
}

pub(crate) fn selection_changed(state: &mut MountedUIInstance, owner: u32) {
    if state.view().node(owner).tag != "acacia-tabs" {
        return;
    }
    if let Some(mut live) = state.live_node_mut(owner) {
        live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    }
    let fallback = selected(state.view(), owner);
    restore_hidden_focus(state, owner, fallback);
}

pub(crate) fn value_changed(state: &mut MountedUIInstance, owner: u32, name: &str, was_details_open: bool) {
    match (state.view().node(owner).tag.as_str(), name) {
        ("details", "open") => {
            let now_open = expanded(state.view(), owner);
            // The body's `::details-content` and the summary's marker are
            // drawn from the open state, so both restyle and repaint with it.
            if let Some(mut live) = state.live_node_mut(owner) {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            let summary = details_summary(state.view(), owner);
            if let Some(summary) = summary
                && let Some(mut live) = state.live_node_mut(summary)
            {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            restore_hidden_focus(state, owner, summary);
            if was_details_open != now_open {
                if now_open && let Some(group) = details_group_name(state.view(), owner).map(str::to_owned) {
                    for other in other_open_in_group(state.view(), owner, &group) {
                        set_expanded(state, other, false);
                    }
                }
                state.pending_details_toggles.push((owner, now_open));
            }
        }
        ("details", "name") => {
            if expanded(state.view(), owner)
                && let Some(group) = details_group_name(state.view(), owner).map(str::to_owned)
                && !other_open_in_group(state.view(), owner, &group).is_empty()
            {
                set_expanded(state, owner, false);
            }
        }
        ("acacia-tabs", "value") => {
            let selection = MountedSelection {
                index: None,
                keys: vec![UISelectionKey::Text(
                    state.value_at(owner, "value").unwrap_or_default().to_owned(),
                )],
            };
            if let Some(mut live) = state.live_node_mut(owner) {
                live.set_selection(selection);
            }
        }
        _ => {}
    }
}

/// Publish every queued `<details>` `toggle` event (`UIEventId::Popup` `Start`
/// when opened, `End` when closed) in the order the state transitions happened.
pub fn flush_toggle_events(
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
        if !state.is_live(details) {
            continue;
        }
        let phase = if now_open {
            UIEventPhase::Start
        } else {
            UIEventPhase::End
        };
        let source = UIActionSource::new(state, details);
        let popup = source.element;
        push_ui_event(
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

fn restore_hidden_focus(state: &mut MountedUIInstance, owner: u32, fallback: Option<u32>) {
    let Some(focused) = state.focused_node else {
        return;
    };
    if !crate::systems::focus::contains(state.view(), owner, focused) || shown(state.view(), focused) {
        return;
    }
    let fallback = fallback.filter(|&node| !super::is_within_disabled_control(state.view(), node));
    crate::systems::focus::seat_focus(state, fallback, state.focus_modality);
}

pub fn invoke(state: &mut MountedUIInstance, control: u32) -> Option<(u32, UIBindingValue)> {
    if super::split::is_split(state.view(), control) {
        let expanded = !super::split::expanded(state.view(), control);
        if let Some(mut live) = state.live_node_mut(control) {
            live.set_value("open", if expanded { "true" } else { "false" });
        }
        return Some((
            control,
            UIBindingValue::number(f64::from(super::control_value(state.view(), control))),
        ));
    }
    if state.view().node(control).tag == "acacia-tab" {
        let owner = tabs_owner(state.view(), control)?;
        let value = key(state.view(), control);
        if !state.live_node_mut(owner).is_some_and(|mut live| {
            live.set_selection(MountedSelection {
                index: None,
                keys: vec![value.clone()],
            })
        }) {
            return None;
        }
        let UISelectionKey::Text(text) = value else {
            return None;
        };
        return Some((owner, UIBindingValue::text(text)));
    }
    let owner = details_owner(state.view(), control)?;
    let value = !expanded(state.view(), owner);
    set_expanded(state, owner, value);
    Some((owner, UIBindingValue::boolean(value)))
}

pub(crate) fn tab_stop(view: MountedDom<'_>, node: u32) -> bool {
    if view.node(node).tag != "acacia-tab" {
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

pub fn tab_step(view: MountedDom<'_>, tab: u32, direction: UIFocusDirection) -> Option<u32> {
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
pub(crate) fn append_marker(geo: &mut NodeGeometry, view: MountedDom<'_>, summary: u32, content: &Rect, opacity: f32) {
    let Some(details) = details_owner(view, summary) else {
        return;
    };
    let own = view.style(summary);
    if own.display != Display::ListItem || own.list_style_type == ListStyleType::None {
        return;
    }
    let style = view.parts.get(summary, PseudoElement::Marker).unwrap_or(own);
    if matches!(style.content, GeneratedContent::None)
        || style.display == Display::None
        || style.visibility != Visibility::Visible
        || style.opacity <= 0.0
    {
        return;
    }
    let size = (style.font_size * MARKER_SIZE).round().max(4.0);
    let line = view.line_height(own, own.font_size);
    let left = content.x - style.font_size * MARKER_GAP - size;
    let top = content.y + ((line - size) * 0.5).round();
    let color = paint_color(
        [style.color.r, style.color.g, style.color.b, style.color.a],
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
    view: MountedDom<'_>,
    tree: &LayoutTree,
    details: u32,
    rect: Rect,
    opacity: f32,
    geo: &mut NodeGeometry,
) {
    if view.node(details).tag != "details" || !expanded(view, details) {
        return;
    }
    let Some(style) = view.parts.get(details, PseudoElement::DetailsContent) else {
        return;
    };
    if style.display == Display::None || style.visibility != Visibility::Visible || style.opacity <= 0.0 {
        return;
    }
    let Some(node) = view.live_node(details).and_then(|live| live.state().taffy_node) else {
        return;
    };
    let content = crate::systems::coordinates::content_rect(tree, node, rect);
    let top = details_summary(view, details)
        .and_then(|summary| view.live_node(summary)?.state().taffy_node)
        .map_or(content.y, |summary| {
            let summary = tree.layout(summary);
            (rect.y + summary.y + summary.height).max(content.y)
        });
    let height = content.y + content.height - top;
    let fill = style.background_color;
    if fill.a <= 0.0 || content.width <= 0.0 || height <= 0.0 {
        return;
    }
    geo.control_rects.push(fill_rect(
        content.x,
        top,
        content.width,
        height,
        paint_color([fill.r, fill.g, fill.b, fill.a], opacity * style.opacity),
    ));
}
