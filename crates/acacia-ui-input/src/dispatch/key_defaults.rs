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
    let mut down = false;
    let mut space_up = false;
    for event in &keyboard.key_events {
        let pending = publish_key(world, window, canvases, event);
        if super::super::default_action::drain(world, pending) {
            down |= event.phase == UiEventPhase::Start;
            space_up |= event.phase == UiEventPhase::End && event.key == "Space";
        }
    }
    if !down && !space_up {
        return Cow::Borrowed(keyboard);
    }
    let mut step = if down {
        UiInputKeyStep {
            pointer_sequence: keyboard.pointer_sequence,
            modifiers: keyboard.modifiers,
            text_events: keyboard
                .text_events
                .iter()
                .filter(|event| !matches!(event, acacia_ui_api::input_port::UiInputTextEvent::KeyText(_)))
                .cloned()
                .collect(),
            composition: keyboard.composition.clone(),
            key_events: keyboard.key_events.clone(),
            ..UiInputKeyStep::default()
        }
    } else {
        keyboard.clone()
    };
    if space_up {
        step.key_events
            .retain(|event| event.key != "Space" || event.phase != UiEventPhase::End);
        if let Some(store) = world.get_resource_mut::<UiDocumentStore>() {
            for &canvas in canvases {
                if let Some(state) = store.get_mut(canvas) {
                    state.space_activation = None;
                }
            }
        }
    }
    Cow::Owned(step)
}

fn publish_key(
    world: &World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    event: &UiInputKeyTransition,
) -> Option<u64> {
    let store = world.get_resource::<UiDocumentStore>()?;
    let screens = world.get_resource::<UiScreenStack>();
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
    let mut stream = UiActionSink::new(&mut queue);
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
