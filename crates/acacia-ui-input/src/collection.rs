use super::*;
use acacia_ui_api::UISelectionMode;
use acacia_ui_mount::MountedSelection;

pub(super) fn projected_row_root(view: UITreeView<'_, '_>, view_element: Entity, target: Entity) -> Option<Entity> {
    let mut current = Some(target);
    while let Some(node) = current {
        let parent = view.parent(node);
        if parent == Some(view_element) {
            return Some(node);
        }
        current = parent;
    }
    None
}

pub(super) fn select(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
    target: Entity,
    navigation: bool,
) {
    let Some((view_index, _)) = state.projected_item(target) else {
        return;
    };
    let element = state.collection_views[view_index].element;
    if state.keyed_view(element).is_none() {
        return;
    }
    let Some((mode, key)) = ({
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        (|| {
            let root = projected_row_root(view, element, target)?;
            if nearest_interactive_control(view, target).is_some_and(|control| control != root) {
                return None;
            }
            let mode = UISelectionMode::for_element(
                view.tag(element),
                view.value(element, acacia_ui_api::SELECTION_MODE_ATTRIBUTE),
                view.value(element, "multiple"),
            );
            if mode == UISelectionMode::None {
                return None;
            }
            let key = view.item_key(root).cloned().expect("projected key");
            Some((mode, key))
        })()
    }) else {
        return;
    };
    let control = modifiers.contains(UIActionModifiers::CONTROL) || modifiers.contains(UIActionModifiers::META);
    let shift = modifiers.contains(UIActionModifiers::SHIFT);
    if navigation && control && !shift {
        return;
    }
    let keys = state.logical_keys(world, view_index);
    let mut selected = state.selection_at(world, element).keys;
    if mode == UISelectionMode::Single {
        selected = vec![key.clone()];
    } else if shift {
        let anchor = state
            .selection_anchor(view_index)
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
        state.set_selection_anchor(view_index, Some(key));
    }
    state.set_selection_slot(
        world,
        element,
        MountedSelection {
            index: None,
            keys: selected,
        },
    );
    acacia_ui_mount::systems::selection_actions::flush(world, state, stream, canvas, modifiers);
}

pub(super) fn jump(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
    op: Option<StepOp>,
) -> bool {
    let Some(op) = op else {
        return false;
    };
    let answered_directions = {
        let views = UIWorldViews::new(world);
        super::navigate::answers_directions(views.tree(state), state.focused_node)
    };
    if matches!(op, StepOp::Increment | StepOp::Decrement) || answered_directions {
        return false;
    }
    let Some(focus) = state
        .focused_node
        .and_then(|node| state.collection_focus_at(world, node))
        .or_else(|| state.logical_focus.clone())
    else {
        return false;
    };
    let keys = state.logical_keys(world, focus.view);
    let Some(at) = keys.iter().position(|key| key == &focus.key) else {
        return false;
    };
    let view_element = state.collection_views[focus.view].element;
    let height = {
        let views = UIWorldViews::new(world);
        views
            .tree(state)
            .taffy_node(view_element)
            .map(|node| state.layout_tree.layout(node).height)
            .unwrap_or(0.0)
    };
    let estimate = state
        .virtual_list_layout(world, focus.view, view_element)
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
    let previous = state.focused_node.map(|node| UIActionSource::new(world, state, node));
    let Ok(target) = state.materialize_collection_target(world, focus.view, &keys[index], focus.local) else {
        return true;
    };
    let Some(target) = ({
        let views = UIWorldViews::new(world);
        focus_target(views.tree(state), target)
    }) else {
        return true;
    };
    seat_focus(world, state, Some(target), UIFocusModality::Keyboard);
    let next = UIActionSource::new(world, state, target);
    if previous.as_ref().map(|source| source.element) != Some(next.element) {
        focus::flush_field_commit(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            state.target_window,
            modifiers,
        );
        push_focus_change(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            state.target_window,
            modifiers,
            previous,
            Some(next),
        );
    }
    select(world, state, stream, canvas, modifiers, target, true);
    true
}
