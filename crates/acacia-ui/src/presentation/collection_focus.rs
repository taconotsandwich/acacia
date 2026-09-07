use crate::action_stream::UiActionStream;
use crate::{MountedUiInstance, UiSelectionKey};
use acacia_core::Entity;
use acacia_ui_api::{UiCommandError, UiElementId};

/// Focus a record's local element, expanding its ancestors and scrolling it into view.
pub fn try_presentation_collection_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: UiElementId,
    key: &UiSelectionKey,
    local_id: &str,
) -> Result<UiElementId, UiCommandError> {
    let node = super::element_of(state, element)?;
    let view = state
        .keyed_view(node)
        .ok_or(UiCommandError::WrongValueKind)?;
    let template = state
        .document
        .item_template(state.document.collection_views[view].template)
        .ok_or(UiCommandError::UnknownElement)?;
    let local = if local_id.is_empty() {
        template.dom.root
    } else {
        template
            .dom
            .nodes
            .iter()
            .position(|node| {
                node.id.as_deref() == Some(local_id) || node.local_id.as_deref() == Some(local_id)
            })
            .map(|index| index as u32)
            .ok_or(UiCommandError::UnknownElement)?
    };
    let previous = state
        .focused_node
        .map(|node| crate::systems::UiActionSource::new(state, node));
    let target = state.materialize_collection_target(view, key, local)?;
    let target = crate::systems::focus_target(state.view(), target)
        .ok_or(UiCommandError::PropertyNotWritable)?;
    crate::systems::seat_focus(
        state,
        Some(target),
        crate::systems::UiFocusModality::Programmatic,
    );
    let next = crate::systems::UiActionSource::new(state, target);
    if previous.map(|source| source.element) != Some(next.element) {
        crate::systems::push_focus_change(
            stream,
            canvas,
            state.target_window,
            acacia_ui_api::UiActionModifiers::EMPTY,
            previous,
            Some(next),
        );
    }
    Ok(next.element)
}
