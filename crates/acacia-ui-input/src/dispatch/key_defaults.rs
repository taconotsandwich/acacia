use std::borrow::Cow;

use acacia_ui_api::input_port::UiInputKeyTransition;
use acacia_ui_mount::systems::push_node_event;

use super::*;

/// Give each key event a dispatch before running any key defaults.
pub(crate) fn key_defaults<'a>(
    world: &mut World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    keyboard: &'a UiInputKeyStep,
) -> Cow<'a, UiInputKeyStep> {
    let Some(event) = &keyboard.key_event else {
        return Cow::Borrowed(keyboard);
    };
    let pending = publish_key(world, window, canvases, event);
    if !super::super::default_action::drain(world, pending) {
        return Cow::Borrowed(keyboard);
    }
    if event.phase == UiEventPhase::Start {
        return Cow::Owned(UiInputKeyStep {
            pointer_sequence: keyboard.pointer_sequence,
            modifiers: keyboard.modifiers,
            text_events: keyboard
                .text_events
                .iter()
                .filter(|event| !matches!(event, acacia_ui_api::input_port::UiInputTextEvent::KeyText(_)))
                .cloned()
                .collect(),
            composition: keyboard.composition.clone(),
            key_event: keyboard.key_event.clone(),
            ..UiInputKeyStep::default()
        });
    }
    if event.phase == UiEventPhase::End && event.key == "Space" {
        if let Some(store) = world.get_resource_mut::<UIDocumentStore>() {
            for &canvas in canvases {
                if let Some(state) = store.get_mut(canvas) {
                    state.space_activation = None;
                }
            }
        }
        let mut step = keyboard.clone();
        step.key_event = None;
        return Cow::Owned(step);
    }
    Cow::Borrowed(keyboard)
}

fn publish_key(
    world: &World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    event: &UiInputKeyTransition,
) -> Option<u64> {
    let store = world.get_resource::<UIDocumentStore>()?;
    let screens = world.get_resource::<UIScreenStack>();
    let canvas = navigate::answering_canvas_with_screens(&store, screens.as_deref(), canvases)?;
    let state = store.get(canvas)?;
    let target = state
        .focused_node
        .filter(|&node| node_accepts_input(state, node))
        .unwrap_or_else(|| focus::active_trap(state.view()).unwrap_or_else(|| state.view().root()));
    if !node_accepts_input(state, target) {
        return None;
    }
    let mut queue = world.resources().borrow_mut::<acacia_events::EngineEventQueue>()?;
    let mut stream = UIActionSink::new(&mut queue);
    let text = stream.push_text(&event.key)?;
    push_node_event(
        Some(&mut stream),
        state,
        canvas,
        target,
        window,
        UiEventKey::key(&event.key, event.phase),
        event.modifiers,
        UiActionPayloadData::Value(acacia_ui_api::UiValue::text(text)),
    );
    stream.pending_default()
}
