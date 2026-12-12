use super::*;
use acacia_ui_api::UiSelectionMode;
use acacia_ui_mount::MountedSelection;

pub(super) fn projected_row_root(view: MountedDom<'_>, view_element: u32, target: u32) -> Option<u32> {
    let mut current = Some(target);
    while let Some(node) = current {
        let live = view.live_node(node)?;
        if live.parent() == Some(view_element) {
            return Some(node);
        }
        current = live.parent();
    }
    None
}

pub(super) fn select(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: acacia_core::Entity,
    modifiers: acacia_ui_api::UiActionModifiers,
    target: u32,
    navigation: bool,
) {
    let Some((view, _)) = state.projected_item(target) else {
        return;
    };
    let element = state.collection_views[view].element;
    if state.keyed_view(element).is_none() {
        return;
    }
    let Some(root) = projected_row_root(state.view(), element, target) else {
        return;
    };
    if nearest_interactive_control(state.view(), target).is_some_and(|control| control != root) {
        return;
    }
    let mode = UiSelectionMode::for_element(
        &state.view().node(element).tag,
        state.value_at(element, acacia_ui_api::SELECTION_MODE_ATTRIBUTE),
        state.value_at(element, "multiple"),
    );
    if mode == UiSelectionMode::None {
        return;
    }
    let key = state
        .view()
        .live_node(root)
        .and_then(|node| node.state().item_key.clone())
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
        let anchor = state
            .selection_anchor(view)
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
        state.set_selection_anchor(view, Some(key));
    }
    if let Some(mut node) = state.live_node_mut(element) {
        node.set_selection(MountedSelection {
            index: None,
            keys: selected,
        });
    }
    acacia_ui_mount::systems::selection_actions::flush(state, stream, canvas, modifiers);
}

pub(super) fn jump(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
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
    let view_element = state.collection_views[focus.view].element;
    let height = state
        .view()
        .live_node(view_element)
        .and_then(|node| node.state().taffy_node)
        .map(|node| state.layout_tree.layout(node).height)
        .unwrap_or(0.0);
    let estimate = state
        .virtual_list_layout(focus.view, view_element)
        .map(|layout| layout.estimate())
        .unwrap_or(24.0);
    let page = (height / estimate).floor().max(1.0) as usize;
    let index = match op {
        StepOp::Home => 0,
        StepOp::End => keys.len() - 1,
        StepOp::PageIncrement => at.saturating_sub(page),
        StepOp::PageDecrement => (at + page).min(keys.len() - 1),
        _ => return false,
    };
    let previous = state.focused_node.map(|node| UiActionSource::new(state, node));
    let Ok(target) = state.materialize_collection_target(focus.view, &keys[index], focus.local) else {
        return true;
    };
    let Some(target) = focus_target(state.view(), target) else {
        return true;
    };
    seat_focus(state, Some(target), UiFocusModality::Keyboard);
    let next = UiActionSource::new(state, target);
    if previous.as_ref().map(|source| source.element) != Some(next.element) {
        focus::flush_field_commit(state, stream.as_deref_mut(), canvas, state.target_window, modifiers);
        push_focus_change(
            state,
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
