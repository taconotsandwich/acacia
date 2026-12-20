use std::borrow::Cow;

use acacia_ui_api::input_port::UIInputKeyTransition;
use acacia_ui_mount::systems::push_node_event;

use super::*;

/// Give each key event a dispatch before running any key defaults.
pub(crate) fn key_defaults<'a>(
    world: &mut World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    keyboard: &'a UIInputKeyStep,
) -> Cow<'a, UIInputKeyStep> {
    let Some(event) = &keyboard.key_event else {
        return Cow::Borrowed(keyboard);
    };
    let pending = publish_key(world, window, canvases, event);
    if !super::super::default_action::drain(world, pending) {
        return Cow::Borrowed(keyboard);
    }
    if event.phase == UIEventPhase::Start {
        return Cow::Owned(UIInputKeyStep {
            pointer_sequence: keyboard.pointer_sequence,
            modifiers: keyboard.modifiers,
            text_events: keyboard
                .text_events
                .iter()
                .filter(|event| !matches!(event, acacia_ui_api::input_port::UIInputTextEvent::KeyText(_)))
                .cloned()
                .collect(),
            composition: keyboard.composition.clone(),
            key_event: keyboard.key_event.clone(),
            ..UIInputKeyStep::default()
        });
    }
    if event.phase == UIEventPhase::End && event.key == "Space" {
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
    event: &UIInputKeyTransition,
) -> Option<u64> {
    let store = world.get_resource::<UIDocumentStore>()?;
    let osk = world.get_resource::<super::super::osk::UIOnScreenKeyboard>();
    let canvas = navigate::answering_canvas(&store, osk.as_deref(), canvases)?;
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
        UIEventKey::key(&event.key, event.phase),
        event.modifiers,
        UIActionPayloadData::Value(acacia_ui_api::UIValue::text(text)),
    );
    stream.pending_default()
}
