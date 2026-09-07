use super::*;
use crate::MountedSelection;
use acacia_ui_api::{UiFocusDirection, UiSelectionMode};

pub(super) fn select(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    modifiers: acacia_ui_api::UiActionModifiers,
    target: u32,
    navigation: bool,
) {
    let Some((view, item)) = state.projected_item(target) else {
        return;
    };
    let element = state.document.collection_views[view].element;
    if state.keyed_view(element).is_none() {
        return;
    }
    let projection = state
        .collections
        .projection(view)
        .expect("collection projection");
    let root = projection.items[item].root;
    if nearest_interactive_control(state.view(), target).is_some_and(|control| control != root) {
        return;
    }
    let mode = UiSelectionMode::for_element(
        &state.view().node(element).tag,
        state.value_at(element, "selection-mode"),
        state.value_at(element, "multiple"),
    );
    if mode == UiSelectionMode::None {
        return;
    }
    let key = state.nodes[root as usize]
        .item_key
        .clone()
        .expect("projected key");
    let control = modifiers.contains(acacia_ui_api::UiActionModifiers::CONTROL)
        || modifiers.contains(acacia_ui_api::UiActionModifiers::META);
    let shift = modifiers.contains(acacia_ui_api::UiActionModifiers::SHIFT);
    if navigation && control && !shift {
        return;
    }
    let keys = state.logical_keys(view);
    let mut selected = state.selection_at(element).keys.clone();
    if mode == UiSelectionMode::Single {
        selected = vec![key.clone()];
    } else if shift {
        let anchor = projection
            .selection_anchor
            .as_ref()
            .filter(|anchor| keys.contains(anchor))
            .unwrap_or(&key);
        let from = keys.iter().position(|known| known == anchor);
        let to = keys.iter().position(|known| known == &key);
        if let (Some(from), Some(to)) = (from, to) {
            if !control {
                selected.clear();
            }
            for key in &keys[from.min(to)..=from.max(to)] {
                if !selected.contains(key) {
                    selected.push(key.clone());
                }
            }
        }
    } else if control {
        if selected.contains(&key) {
            selected.retain(|known| known != &key);
        } else {
            selected.push(key.clone());
        }
    } else {
        selected = vec![key.clone()];
    }
    if !shift {
        state
            .collections
            .projection_mut(view)
            .unwrap()
            .selection_anchor = Some(key);
    }
    state.set_selection_at(
        element,
        MountedSelection {
            index: None,
            keys: selected,
        },
    );
    crate::systems::selection_actions::flush(state, stream, canvas, modifiers);
}

pub(crate) fn direction(
    state: &mut MountedUiInstance,
    step: UiFocusDirection,
) -> Option<Option<u32>> {
    if !matches!(step, UiFocusDirection::Up | UiFocusDirection::Down) {
        return None;
    }
    let focus = state
        .focused_node
        .and_then(|node| state.collection_focus_at(node))
        .or_else(|| state.logical_focus.clone())?;
    if state.focused_node.is_some_and(|node| {
        state
            .value_at(
                node,
                if step == UiFocusDirection::Up {
                    "navigation-up"
                } else {
                    "navigation-down"
                },
            )
            .is_some()
    }) {
        return None;
    }
    let keys = state.logical_keys(focus.view);
    let at = keys.iter().position(|key| key == &focus.key)?;
    let target = if step == UiFocusDirection::Up {
        at.checked_sub(1)
    } else {
        (at + 1 < keys.len()).then_some(at + 1)
    };
    Some(target.and_then(|index| {
        state
            .materialize_collection_target(focus.view, &keys[index], focus.local)
            .ok()
            .and_then(|node| focus_target(state.view(), node))
    }))
}

pub(super) fn jump(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: acacia_core::Entity,
    modifiers: acacia_ui_api::UiActionModifiers,
    op: Option<StepOp>,
) -> bool {
    let Some(op) = op else {
        return false;
    };
    if matches!(op, StepOp::Increment | StepOp::Decrement)
        || super::navigate::answers_directions(state.view(), state.focused_node)
    {
        return false;
    }
    let Some(focus) = state
        .focused_node
        .and_then(|node| state.collection_focus_at(node))
        .or_else(|| state.logical_focus.clone())
    else {
        return false;
    };
    let keys = state.logical_keys(focus.view);
    let Some(at) = keys.iter().position(|key| key == &focus.key) else {
        return false;
    };
    let view = &state.document.collection_views[focus.view];
    let height = state.nodes[view.element as usize]
        .taffy_node
        .map(|node| state.layout_tree.layout(node).height)
        .unwrap_or(0.0);
    let page = (height / view.layout.unwrap().estimate()).floor().max(1.0) as usize;
    let index = match op {
        StepOp::Home => 0,
        StepOp::End => keys.len() - 1,
        StepOp::PageIncrement => at.saturating_sub(page),
        StepOp::PageDecrement => (at + page).min(keys.len() - 1),
        _ => return false,
    };
    let previous = state
        .focused_node
        .map(|node| UiActionSource::new(state, node));
    let Ok(target) = state.materialize_collection_target(focus.view, &keys[index], focus.local)
    else {
        return true;
    };
    let Some(target) = focus_target(state.view(), target) else {
        return true;
    };
    reduce::seat_focus(state, Some(target), UiFocusModality::Keyboard);
    let next = UiActionSource::new(state, target);
    if previous.map(|source| source.element) != Some(next.element) {
        publish::push_focus_change(
            stream.as_deref_mut(),
            canvas,
            state.target_window,
            modifiers,
            previous,
            Some(next),
        );
    }
    select(state, stream, canvas, modifiers, target, true);
    true
}
