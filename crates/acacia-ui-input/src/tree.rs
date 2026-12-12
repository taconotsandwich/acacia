use acacia_ui_api::UiFocusDirection;
use acacia_ui_mount::MountedUiInstance;

pub(super) enum Navigation {
    Focus(Option<u32>),
    Expanded(u32, bool),
}

pub(super) fn disclosure(state: &MountedUiInstance, target: u32, point: [f32; 2]) -> Option<u32> {
    let (view, _) = state.tree_item(target)?;
    let element = state.collection_views[view].element;
    let root = super::collection::projected_row_root(state.view(), element, target)?;
    if super::nearest_interactive_control(state.view(), target).is_some_and(|control| control != root) {
        return None;
    }
    state.view().live_node(root)?.state().item_expanded?;
    let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        root,
    )?;
    let point = coordinates.transform.inverse()?.project(point)?;
    let rect = coordinates.border_box;
    // Only the disclosure gutter folds a row. Its label selects the record,
    // and keyboard invocation keeps selection separate from left/right folding.
    if point[0] < rect.x || point[0] >= rect.x + 16.0 || point[1] < rect.y || point[1] >= rect.y + rect.height {
        return None;
    }
    Some(root)
}

pub(super) fn invoke(state: &mut MountedUiInstance, root: u32) -> Option<bool> {
    let (view, _) = state.tree_item(root)?;
    let (expanded, key) = {
        let live = state.view().live_node(root)?;
        let expanded = live.state().item_expanded?;
        let key = live.state().item_key.clone().expect("projected row");
        (expanded, key)
    };
    let element = state.collection_views[view].element;
    acacia_ui_mount::set_presentation_tree_expanded(state, state.identify(element), &key, !expanded)
        .unwrap_or(false)
        .then_some(!expanded)
}

/// Tree left/right keys expand a branch or move between child and parent.
pub(super) fn navigate(state: &mut MountedUiInstance, direction: UiFocusDirection) -> Option<Navigation> {
    if !matches!(direction, UiFocusDirection::Left | UiFocusDirection::Right) {
        return None;
    }
    let focused = state.focused_node?;
    let (view, _) = state.tree_item(focused)?;
    let element = state.collection_views[view].element;
    let collection = state.collection_views[view].collection;
    let root = super::collection::projected_row_root(state.view(), element, focused)?;
    let (key, expanded) = {
        let live = state.view().live_node(root)?;
        (
            live.state().item_key.clone()?,
            live.state().item_expanded.unwrap_or(false),
        )
    };
    let records = state.collection_records(collection)?;
    let child = records
        .iter()
        .find(|record| record.parent.as_ref() == Some(&key))
        .map(|record| record.key.clone());
    let parent = records
        .iter()
        .find(|record| record.key == key)
        .and_then(|record| record.parent.clone());
    if (direction == UiFocusDirection::Right && !expanded && child.is_some())
        || (direction == UiFocusDirection::Left && expanded)
    {
        let _ = acacia_ui_mount::set_presentation_tree_expanded(state, state.identify(element), &key, !expanded);
        return Some(Navigation::Expanded(root, !expanded));
    }
    let target = if direction == UiFocusDirection::Right {
        child
    } else {
        parent
    };
    Some(Navigation::Focus(
        target.and_then(|key| state.materialize_collection_target(view, &key, 0).ok()),
    ))
}
