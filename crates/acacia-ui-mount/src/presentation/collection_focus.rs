use crate::action_events::UiActionSink;
use crate::{MountedUiInstance, UiSelectionKey};
use acacia_core::Entity;
use acacia_ui_api::{UiCommandError, UiElementId};

/// Focus a record's local element, expanding its ancestors and scrolling it into view.
pub fn try_presentation_collection_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    element: UiElementId,
    key: &UiSelectionKey,
    local_id: &str,
) -> Result<UiElementId, UiCommandError> {
    let node = super::element_of(state, element)?;
    let view = state.keyed_view(node).ok_or(UiCommandError::WrongValueKind)?;
    let template = state
        .item_template(state.collection_views[view].template)
        .ok_or(UiCommandError::UnknownElement)?;
    let local = if local_id.is_empty() {
        template.dom.root
    } else {
        template
            .dom
            .nodes
            .iter()
            .position(|node| node.id.as_deref() == Some(local_id) || node.local_id.as_deref() == Some(local_id))
            .map(|index| index as u32)
            .ok_or(UiCommandError::UnknownElement)?
    };
    let previous = state.focused_node.map(|node| crate::UiActionSource::new(state, node));
    let target = state.materialize_collection_target(view, key, local)?;
    let target =
        crate::systems::focus::focus_target(state.view(), target).ok_or(UiCommandError::PropertyNotWritable)?;
    crate::systems::focus::seat_focus(state, Some(target), crate::systems::UiFocusModality::Programmatic);
    let next = crate::UiActionSource::new(state, target);
    let element = next.element;
    if previous.as_ref().map(|source| source.element) != Some(element) {
        let mut stream = stream;
        crate::systems::focus::flush_field_commit(
            state,
            stream.as_deref_mut(),
            canvas,
            state.target_window,
            acacia_ui_api::UiActionModifiers::EMPTY,
        );
        crate::systems::focus::push_focus_change(
            state,
            stream,
            canvas,
            state.target_window,
            acacia_ui_api::UiActionModifiers::EMPTY,
            previous,
            Some(next),
        );
    }
    Ok(element)
}
