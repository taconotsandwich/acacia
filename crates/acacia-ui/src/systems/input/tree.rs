use crate::MountedUiInstance;
use acacia_ui_api::UiFocusDirection;

pub(super) enum Navigation {
    Focus(Option<u32>),
    Expanded(u32, bool),
}

pub(super) fn invoke(state: &mut MountedUiInstance, target: u32) -> bool {
    let Some((view, item)) = state.tree_item(target) else {
        return false;
    };
    let projection = state.collections.projection(view).expect("projected tree");
    let root = projection.items[item].root;
    if super::nearest_interactive_control(state.view(), target)
        .is_some_and(|control| control != root)
    {
        return false;
    }
    let Some(expanded) = state.nodes[root as usize].item_expanded else {
        return false;
    };
    let key = state.nodes[root as usize]
        .item_key
        .clone()
        .expect("projected row");
    let element = state.document.collection_views[view].element;
    crate::set_presentation_tree_expanded(state, state.identify(element), &key, !expanded)
        .unwrap_or(false)
}

/// Tree left/right keys expand a branch or move between child and parent.
pub(super) fn navigate(
    state: &mut MountedUiInstance,
    direction: UiFocusDirection,
) -> Option<Navigation> {
    if !matches!(direction, UiFocusDirection::Left | UiFocusDirection::Right) {
        return None;
    }
    let focused = state.focused_node?;
    let (view, item) = state.tree_item(focused)?;
    let element = state.document.collection_views[view].element;
    let collection = state.document.collection_views[view].collection;
    let root = state.collections.projection(view)?.items[item].root;
    let key = state.nodes[root as usize].item_key.clone()?;
    let records = state.collection_records(collection)?;
    let child = records
        .iter()
        .find(|record| record.parent.as_ref() == Some(&key))
        .map(|record| record.key.clone());
    let parent = records
        .iter()
        .find(|record| record.key == key)
        .and_then(|record| record.parent.clone());
    let expanded = state.collections.projection(view)?.expanded.contains(&key);
    if (direction == UiFocusDirection::Right && !expanded && child.is_some())
        || (direction == UiFocusDirection::Left && expanded)
    {
        let _ =
            crate::set_presentation_tree_expanded(state, state.identify(element), &key, !expanded);
        return Some(Navigation::Expanded(root, !expanded));
    }
    let target = if direction == UiFocusDirection::Right {
        child
    } else {
        parent
    };
    Some(Navigation::Focus(target.and_then(|key| {
        let projection = state.collections.projection(view)?;
        Some(projection.items[projection.item_of(&key)?].root)
    })))
}
