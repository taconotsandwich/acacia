use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIFocusDirection;
use acacia_ui_mount::MountedUIInstance;
use acacia_ui_mount::ecs_dom::UIWorldViews;

pub(super) enum Navigation {
    Focus(Option<Entity>),
    Expanded(Entity, bool),
}

pub(super) fn disclosure(world: &World, state: &MountedUIInstance, target: Entity, point: [f32; 2]) -> Option<Entity> {
    let (view_index, _) = state.tree_item(world, target)?;
    let element = state.collection_views[view_index].element;
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let root = super::collection::projected_row_root(view, element, target)?;
    if super::nearest_interactive_control(view, target).is_some_and(|control| control != root) {
        return None;
    }
    view.item_expanded(root)?;
    let coordinates = acacia_ui_mount::systems::coordinates::absolute_node_coordinates(
        view,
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

pub(super) fn invoke(world: &mut World, state: &mut MountedUIInstance, root: Entity) -> Option<bool> {
    let (view_index, _) = state.tree_item(world, root)?;
    let (expanded, key) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let expanded = view.item_expanded(root)?;
        let key = view.item_key(root).cloned().expect("projected row");
        (expanded, key)
    };
    let element = state.collection_views[view_index].element;
    acacia_ui_mount::set_presentation_tree_expanded(world, state, state.identify(element), &key, !expanded)
        .unwrap_or(false)
        .then_some(!expanded)
}

/// Tree left/right keys expand a branch or move between child and parent.
pub(super) fn navigate(
    world: &mut World,
    state: &mut MountedUIInstance,
    direction: UIFocusDirection,
) -> Option<Navigation> {
    if !matches!(direction, UIFocusDirection::Left | UIFocusDirection::Right) {
        return None;
    }
    let focused = state.focused_node?;
    let (view_index, _) = state.tree_item(world, focused)?;
    let element = state.collection_views[view_index].element;
    let collection = state.collection_views[view_index].collection;
    let (root, key, expanded) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let root = super::collection::projected_row_root(view, element, focused)?;
        let key = view.item_key(root)?.clone();
        let expanded = view.item_expanded(root).unwrap_or(false);
        (root, key, expanded)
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
    if (direction == UIFocusDirection::Right && !expanded && child.is_some())
        || (direction == UIFocusDirection::Left && expanded)
    {
        let _ = acacia_ui_mount::set_presentation_tree_expanded(world, state, state.identify(element), &key, !expanded);
        return Some(Navigation::Expanded(root, !expanded));
    }
    let target = if direction == UIFocusDirection::Right {
        child
    } else {
        parent
    };
    Some(Navigation::Focus(target.and_then(|key| {
        state.materialize_collection_target(world, view_index, &key, 0).ok()
    })))
}
