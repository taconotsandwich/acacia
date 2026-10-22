use crate::action_stream::UiActionStream;
use crate::{MountedSelection, MountedUiInstance, UiDocumentStore, UiSelectionKey};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UiActionKind, UiActionModifiers, UiActionPayloadData, UiActionSelection, UiCollectionKey,
    UiOptionI64,
};

pub(crate) fn publish(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    let mut keys = Vec::new();
    for key in &selection.keys {
        keys.push(match key {
            UiSelectionKey::Integer(value) => UiCollectionKey::integer(*value),
            UiSelectionKey::Text(value) => {
                let Some(text) = stream.push_text(value) else {
                    return;
                };
                UiCollectionKey::text(text)
            }
        });
    }
    let Some(keys) = stream.push_slice(&keys) else {
        return;
    };
    super::push_ui_action(
        Some(stream),
        canvas,
        super::UiActionSource::new(state, element),
        state.target_window,
        UiActionKind::SelectionChanged,
        modifiers,
        UiActionPayloadData::Selection(UiActionSelection {
            selected_index: selection
                .index
                .map_or_else(UiOptionI64::none, UiOptionI64::some),
            selected_keys: keys,
        }),
    );
}

pub(crate) fn flush(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    modifiers: UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    for pending in std::mem::take(&mut state.pending_selections) {
        publish(
            state,
            Some(stream),
            canvas,
            pending.element,
            &pending.selection,
            modifiers,
        );
    }
}

pub(crate) fn flush_world(world: &World) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let Some(mut stream) = resources.borrow_mut::<UiActionStream>() else {
        return;
    };
    for (&canvas, state) in store.iter_mut() {
        super::focus_actions::flush(state, &mut stream, canvas);
        flush(state, Some(&mut stream), canvas, UiActionModifiers::EMPTY);
    }
}
