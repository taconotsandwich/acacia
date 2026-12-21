use crate::action_events::UIActionSink;
use crate::{MountedSelection, MountedUIInstance, UIDocumentStore, UISelectionKey};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UICollectionKey, UIEventKey, UIPropertyId, UIValue, UIValueData,
};

pub fn publish(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: Entity,
    selection: &MountedSelection,
    modifiers: UIActionModifiers,
) {
    publish_with_key(
        world,
        state,
        stream,
        canvas,
        element,
        selection,
        modifiers,
        UIEventKey::change,
    );
}

/// Publish `<select>` selection edits: `input` followed immediately by `change`.
pub fn publish_select(
    world: &World,
    state: &MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: Entity,
    selection: &MountedSelection,
    modifiers: UIActionModifiers,
) {
    publish_with_key(
        world,
        state,
        stream.as_deref_mut(),
        canvas,
        element,
        selection,
        modifiers,
        UIEventKey::input,
    );
    publish_with_key(
        world,
        state,
        stream,
        canvas,
        element,
        selection,
        modifiers,
        UIEventKey::change,
    );
}

#[allow(clippy::too_many_arguments)]
fn publish_with_key(
    world: &World,
    state: &MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: Entity,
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
    let mut emit = |property: UIPropertyId, value: UIValue| {
        super::push_ui_event(
            world,
            state,
            Some(&mut *stream),
            canvas,
            super::UIActionSource::new(world, state, element),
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
    world: &World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    modifiers: UIActionModifiers,
) {
    let Some(stream) = stream else {
        return;
    };
    for pending in std::mem::take(&mut state.pending_selections) {
        let Ok(element) = state.resolve(world, pending.element) else {
            continue;
        };
        publish(
            world,
            state,
            Some(&mut *stream),
            canvas,
            element,
            &pending.selection,
            modifiers,
        );
    }
    flush_text(world, state, stream, canvas, modifiers);
}

/// Publish each text field whose selection ended somewhere other than where it started.
fn flush_text(
    world: &World,
    state: &mut MountedUIInstance,
    stream: &mut UIActionSink<'_>,
    canvas: Entity,
    modifiers: UIActionModifiers,
) {
    for pending in std::mem::take(&mut state.pending_text_selections) {
        let Ok(control) = state.resolve(world, pending.control) else {
            continue;
        };
        let Some(field) = state.text_field(world, control) else {
            continue;
        };
        if pending.edited || field.selection() == pending.before {
            continue;
        }
        super::push_ui_event(
            world,
            state,
            Some(&mut *stream),
            canvas,
            super::UIActionSource::new(world, state, control),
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
        super::focus_actions::flush(world, state, &mut stream, canvas);
        flush(world, state, Some(&mut stream), canvas, UIActionModifiers::EMPTY);
    }
}
