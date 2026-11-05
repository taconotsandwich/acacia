use acacia_ui_api::{UiCommandError, UiFocusDirection};
use acacia_ui_layout::DirtyFlags;

use crate::UiBindingValue;
use crate::mounted::{MountedDom, MountedSelection, MountedUiInstance, UiSelectionKey};

pub(crate) fn tabs_owner(view: MountedDom<'_>, tab: u32) -> Option<u32> {
    view.parent(tab)
        .filter(|&parent| view.node(parent).tag == "tabs")
}

pub(crate) fn foldout_owner(view: MountedDom<'_>, header: u32) -> Option<u32> {
    view.parent(header)
        .filter(|&parent| view.node(parent).tag == "foldout")
}

pub(crate) fn tabs(view: MountedDom<'_>, owner: u32) -> Vec<u32> {
    view.children(owner)
        .iter()
        .copied()
        .filter(|&node| view.node(node).tag == "tab")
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

fn key(view: MountedDom<'_>, tab: u32) -> UiSelectionKey {
    UiSelectionKey::Text(view.value(tab, "value").unwrap_or_default().to_owned())
}

pub(crate) fn normalize(
    view: MountedDom<'_>,
    owner: u32,
    selection: MountedSelection,
) -> Option<MountedSelection> {
    if view.node(owner).tag != "tabs" {
        return Some(selection);
    }
    let members = tabs(view, owner);
    if selection.index.is_none() && selection.keys.is_empty() {
        return Some(selection);
    }
    let position = if let Some(index) = selection.index {
        usize::try_from(index)
            .ok()
            .filter(|&index| index < members.len())?
    } else {
        if selection.keys.len() != 1 {
            return None;
        }
        members
            .iter()
            .position(|&node| key(view, node) == selection.keys[0])?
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
) -> Result<(), UiCommandError> {
    normalize(view, owner, selection.clone())
        .map(|_| ())
        .ok_or(UiCommandError::WrongValueKind)
}

pub(crate) fn initialize(state: &mut MountedUiInstance) {
    for owner in 0..state.node_count() as u32 {
        if state.view().node(owner).tag != "tabs" {
            continue;
        }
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
            state.set_selection_at(
                owner,
                MountedSelection {
                    index: Some(position as i64),
                    keys: Vec::new(),
                },
            );
        }
    }
}

pub(crate) fn is_selected(view: MountedDom<'_>, node: u32) -> Option<bool> {
    let owner = tabs_owner(view, node)?;
    if view.node(node).tag == "tab" {
        return Some(selected(view, owner) == Some(node));
    }
    let chosen = selected(view, owner);
    Some(chosen.is_some_and(|tab| view.value(tab, "value") == view.value(node, "value")))
}

pub(crate) fn expanded(view: MountedDom<'_>, owner: u32) -> bool {
    view.value(owner, "expanded")
        .is_some_and(|value| value != "false")
}

pub(crate) fn set_expanded(state: &mut MountedUiInstance, owner: u32, value: bool) -> bool {
    state.set_value_at(owner, "expanded", if value { "true" } else { "false" })
}

// This gate is derived independently from the caller's visibility override.
// The cascade turns a closed gate into display:none for layout and painting.
pub(crate) fn shown(view: MountedDom<'_>, node: u32) -> bool {
    let mut current = node;
    while let Some(parent) = view.parent(current) {
        match view.node(parent).tag.as_str() {
            "foldout" if view.node(current).tag != "header" && !expanded(view, parent) => {
                return false;
            }
            "tabs"
                if view.node(current).tag != "tab"
                    && view.node(current).is_element()
                    && !is_selected(view, current).unwrap_or(false) =>
            {
                return false;
            }
            _ => {}
        }
        current = parent;
    }
    true
}

pub(crate) fn selection_changed(state: &mut MountedUiInstance, owner: u32) {
    if state.view().node(owner).tag != "tabs" {
        return;
    }
    state.mark_dirty(owner, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    let fallback = selected(state.view(), owner);
    restore_hidden_focus(state, owner, fallback);
}

pub(crate) fn value_changed(state: &mut MountedUiInstance, owner: u32, name: &str) {
    match (state.view().node(owner).tag.as_str(), name) {
        ("foldout", "expanded") => {
            state.mark_dirty(owner, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
            let header = state
                .view()
                .children(owner)
                .iter()
                .copied()
                .find(|&node| state.view().node(node).tag == "header");
            restore_hidden_focus(state, owner, header);
        }
        ("tabs", "value") => {
            let selection = MountedSelection {
                index: None,
                keys: vec![UiSelectionKey::Text(
                    state
                        .value_at(owner, "value")
                        .unwrap_or_default()
                        .to_owned(),
                )],
            };
            state.set_selection_at(owner, selection);
        }
        _ => {}
    }
}

fn restore_hidden_focus(state: &mut MountedUiInstance, owner: u32, fallback: Option<u32>) {
    let Some(focused) = state.focused_node else {
        return;
    };
    if !crate::systems::input::focus::contains(state.view(), owner, focused)
        || shown(state.view(), focused)
    {
        return;
    }
    let fallback = fallback.filter(|&node| !super::is_within_disabled_control(state.view(), node));
    crate::systems::input::seat_focus(state, fallback, state.focus_modality);
}

pub(crate) fn invoke(state: &mut MountedUiInstance, control: u32) -> Option<(u32, UiBindingValue)> {
    if super::split::is_split(state.view(), control) {
        let expanded = !super::split::expanded(state.view(), control);
        state.set_value_at(control, "expanded", if expanded { "true" } else { "false" });
        return Some((
            control,
            UiBindingValue::Number(f64::from(super::control_value(state.view(), control))),
        ));
    }
    if state.view().node(control).tag == "tab" {
        let owner = tabs_owner(state.view(), control)?;
        let value = key(state.view(), control);
        if !state.set_selection_at(
            owner,
            MountedSelection {
                index: None,
                keys: vec![value.clone()],
            },
        ) {
            return None;
        }
        let UiSelectionKey::Text(text) = value else {
            return None;
        };
        return Some((owner, UiBindingValue::Text(text)));
    }
    let owner = foldout_owner(state.view(), control)?;
    let value = !expanded(state.view(), owner);
    set_expanded(state, owner, value);
    Some((owner, UiBindingValue::Boolean(value)))
}

pub(crate) fn tab_stop(view: MountedDom<'_>, node: u32) -> bool {
    if view.node(node).tag != "tab" {
        return true;
    }
    let Some(owner) = tabs_owner(view, node) else {
        return true;
    };
    let eligible = tabs(view, owner)
        .into_iter()
        .filter(|&node| crate::systems::input::focus::is_focusable(view, node))
        .collect::<Vec<_>>();
    selected(view, owner)
        .filter(|node| eligible.contains(node))
        .or_else(|| eligible.first().copied())
        == Some(node)
}

pub(crate) fn tab_step(view: MountedDom<'_>, tab: u32, direction: UiFocusDirection) -> Option<u32> {
    let owner = tabs_owner(view, tab)?;
    let vertical = view.value(owner, "orientation") == Some("vertical");
    let delta = match (vertical, direction) {
        (false, UiFocusDirection::Right) | (true, UiFocusDirection::Down) => 1,
        (false, UiFocusDirection::Left) | (true, UiFocusDirection::Up) => -1,
        _ => return None,
    };
    let members = tabs(view, owner)
        .into_iter()
        .filter(|&node| crate::systems::input::focus::is_focusable(view, node))
        .collect::<Vec<_>>();
    let index = members.iter().position(|&node| node == tab)?;
    let next = (index as isize + delta).rem_euclid(members.len() as isize) as usize;
    Some(members[next])
}
