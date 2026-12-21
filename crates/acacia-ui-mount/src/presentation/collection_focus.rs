use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICommandError;

use crate::action_events::UIActionSink;
use crate::components::UIElement;
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::{MountedUIInstance, UISelectionKey};

/// Focus a record's local element, expanding its ancestors and scrolling it into view.
pub fn try_presentation_collection_focus(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: Entity,
    key: &UISelectionKey,
    local_id: &str,
) -> Result<Entity, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let view = state.keyed_view(node).ok_or(UICommandError::WrongValueKind)?;
    let template = state
        .item_template(state.collection_views[view].template)
        .ok_or(UICommandError::UnknownElement)?;
    let local = if local_id.is_empty() {
        0
    } else {
        collect_pre_order(world, template.root)
            .into_iter()
            .position(|entity| {
                world.get::<UIElement>(entity).is_some_and(|node| {
                    node.id.as_deref() == Some(local_id) || node.local_id.as_deref() == Some(local_id)
                })
            })
            .map(|index| index as u32)
            .ok_or(UICommandError::UnknownElement)?
    };
    let previous = state
        .focused_node
        .map(|node| crate::UIActionSource::new(world, state, node));
    let target = state.materialize_collection_target(world, view, key, local)?;
    let target = {
        let views = UIWorldViews::new(world);
        crate::systems::focus::focus_target(views.tree(state), target).ok_or(UICommandError::PropertyNotWritable)?
    };
    crate::systems::focus::seat_focus(
        world,
        state,
        Some(target),
        crate::systems::UIFocusModality::Programmatic,
    );
    let next = crate::UIActionSource::new(world, state, target);
    let element = next.node;
    if previous.as_ref().map(|source| source.node) != Some(element) {
        let mut stream = stream;
        crate::systems::focus::flush_field_commit(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            state.target_window,
            acacia_ui_api::UIActionModifiers::EMPTY,
        );
        crate::systems::focus::push_focus_change(
            world,
            state,
            stream,
            canvas,
            state.target_window,
            acacia_ui_api::UIActionModifiers::EMPTY,
            previous,
            Some(next),
        );
    }
    Ok(element)
}
