use crate::action_events::UiActionSink;
use crate::{MountedSelection, MountedUiInstance, UiDocumentStore, UiSelectionKey};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UiActionModifiers, UiActionPayloadData, UiCollectionKey, UiEventKey, UiPropertyId, UiValue, UiValueData,
};

pub fn publish(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UiActionModifiers,
) {
    publish_with_key(state, stream, canvas, element, selection, modifiers, UiEventKey::change);
}

/// Publish `<select>` selection edits: `input` followed immediately by `change`.
pub fn publish_select(
    state: &MountedUiInstance,
    mut stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UiActionModifiers,
) {
    publish_with_key(
        state,
        stream.as_deref_mut(),
        canvas,
        element,
        selection,
        modifiers,
        UiEventKey::input,
    );
    publish_with_key(state, stream, canvas, element, selection, modifiers, UiEventKey::change);
}

fn publish_with_key(
    state: &MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UiActionModifiers,
    make_key: fn(UiPropertyId) -> UiEventKey,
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
    // A selection is two properties, and each one that moved is its own
    // change: the position when there is one, and the keys when there are any.
    // A selection that holds neither still reports its keys, so clearing one
    // is not silent.
    let mut emit = |property: UiPropertyId, value: UiValue| {
        super::push_ui_event(
            state,
            Some(&mut *stream),
            canvas,
            super::UiActionSource::new(state, element),
            state.target_window,
            make_key(property),
            modifiers,
            UiActionPayloadData::Value(value),
        );
    };
    if let Some(index) = selection.index {
        emit(UiPropertyId::SELECTED_INDEX, UiValue::integer(index));
    }
    if selection.index.is_none() || !selection.keys.is_empty() {
        emit(
            UiPropertyId::SELECTED_KEYS,
            UiValue::new(UiValueData::CollectionKeys(keys)),
        );
    }
}

pub fn flush(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionSink<'_>>,
    canvas: Entity,
    modifiers: UiActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    for pending in std::mem::take(&mut state.pending_selections) {
        let Ok(element) = state.resolve(pending.id) else {
            continue;
        };
        publish(
            state,
            Some(&mut *stream),
            canvas,
            element,
            &pending.selection,
            modifiers,
        );
    }
    flush_text(state, stream, canvas, modifiers);
}

/// Publish each text field whose selection ended somewhere other than where it
/// started. The change names the property and carries no value: a range is
/// read back as `text-selection`, which is where it stands now.
fn flush_text(
    state: &mut MountedUiInstance,
    stream: &mut UiActionSink<'_>,
    canvas: Entity,
    modifiers: UiActionModifiers,
) {
    for pending in std::mem::take(&mut state.pending_text_selections) {
        let Ok(control) = state.resolve(pending.id) else {
            continue;
        };
        // A field recycled since it moved has nothing left to report.
        let Some(field) = state.text_field(control) else {
            continue;
        };
        if pending.edited || field.selection() == pending.before {
            continue;
        }
        super::push_ui_event(
            state,
            Some(&mut *stream),
            canvas,
            super::UiActionSource::new(state, control),
            state.target_window,
            UiEventKey::change(UiPropertyId::TEXT_SELECTION),
            modifiers,
            UiActionPayloadData::Value(UiValue::none()),
        );
    }
}

pub fn flush_world(world: &World) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    let Some(mut stream_queue) = resources.borrow_mut::<acacia_events::EngineEventQueue>() else {
        return;
    };
    let mut stream = crate::action_events::UiActionSink::new(&mut stream_queue);
    for (&canvas, state) in store.iter_mut() {
        super::focus_actions::flush(state, &mut stream, canvas);
        flush(state, Some(&mut stream), canvas, UiActionModifiers::EMPTY);
    }
}
