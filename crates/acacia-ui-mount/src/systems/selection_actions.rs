use crate::action_events::UIActionSink;
use crate::{MountedSelection, MountedUIInstance, UIDocumentStore, UISelectionKey};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UICollectionKey, UIEventKey, UIPropertyId, UIValue, UIValueData,
};

pub fn publish(
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UIActionModifiers,
) {
    publish_with_key(state, stream, canvas, element, selection, modifiers, UIEventKey::change);
}

/// Publish `<select>` selection edits: `input` followed immediately by `change`.
pub fn publish_select(
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UIActionModifiers,
) {
    publish_with_key(
        state,
        stream.as_deref_mut(),
        canvas,
        element,
        selection,
        modifiers,
        UIEventKey::input,
    );
    publish_with_key(state, stream, canvas, element, selection, modifiers, UIEventKey::change);
}

fn publish_with_key(
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: u32,
    selection: &MountedSelection,
    modifiers: UIActionModifiers,
    make_key: fn(UIPropertyId) -> UIEventKey,
) {
    let Some(stream) = stream else {
        return;
    };
    let mut keys = Vec::new();
    for key in &selection.keys {
        keys.push(match key {
            UISelectionKey::Integer(value) => UICollectionKey::integer(*value),
            UISelectionKey::Text(value) => {
                let Some(text) = stream.push_text(value) else {
                    return;
                };
                UICollectionKey::text(text)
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
    let mut emit = |property: UIPropertyId, value: UIValue| {
        super::push_ui_event(
            state,
            Some(&mut *stream),
            canvas,
            super::UIActionSource::new(state, element),
            state.target_window,
            make_key(property),
            modifiers,
            UIActionPayloadData::Value(value),
        );
    };
    if let Some(index) = selection.index {
        emit(UIPropertyId::SELECTED_INDEX, UIValue::integer(index));
    }
    if selection.index.is_none() || !selection.keys.is_empty() {
        emit(
            UIPropertyId::SELECTED_KEYS,
            UIValue::new(UIValueData::CollectionKeys(keys)),
        );
    }
}

pub fn flush(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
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
    state: &mut MountedUIInstance,
    stream: &mut UIActionSink<'_>,
    canvas: Entity,
    modifiers: UIActionModifiers,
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
            super::UIActionSource::new(state, control),
            state.target_window,
            UIEventKey::change(UIPropertyId::TEXT_SELECTION),
            modifiers,
            UIActionPayloadData::Value(UIValue::none()),
        );
    }
}

pub fn flush_world(world: &World) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
        return;
    };
    let Some(mut stream_queue) = resources.borrow_mut::<acacia_events::EngineEventQueue>() else {
        return;
    };
    let mut stream = crate::action_events::UIActionSink::new(&mut stream_queue);
    for (&canvas, state) in store.iter_mut() {
        super::focus_actions::flush(state, &mut stream, canvas);
        flush(state, Some(&mut stream), canvas, UIActionModifiers::EMPTY);
    }
}
