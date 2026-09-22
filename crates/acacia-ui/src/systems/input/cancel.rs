use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiPointerButton};

use super::frame::{PointerFrame, RoutedFrame};
use super::publish::pointer_facts;
use super::system::WindowAnswer;
use super::*;

pub(super) fn required(world: &World, window: WindowId) -> bool {
    world
        .get_resource::<acacia_window::WindowInputFrames>()
        .and_then(|frames| {
            frames
                .get(window)
                .map(|frame| !frame.focused() || frame.focus_lost())
        })
        .unwrap_or(false)
}

/// Focus loss releases the backend's buttons to avoid stuck input. Those edges
/// cancel the interactions they held; they never complete a click or a drop.
pub(super) fn window(
    world: &World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    modifiers: UiActionModifiers,
    pointer: &PointerFrame,
    now: f64,
) -> Option<WindowAnswer> {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let mut store = resources.borrow_mut::<UiDocumentStore>()?;
    let mut captures = resources.borrow_mut::<UiPointerCapture>()?;
    captures.retain(|held_on, _, _| held_on != window);
    for &entity in canvases {
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        focus::drop_disabled(state, stream.as_deref_mut(), entity, window, modifiers);
        let routed = RoutedFrame {
            positions: &[],
            canvas: entity,
            window,
            modifiers,
            pointers: &[],
            targets: &[],
        };
        drag::recognize(state, stream.as_deref_mut(), &routed);
        gesture::cancel(state, stream.as_deref_mut(), &routed);
        state.scrollbar_grab = None;
        state.split_grabs.clear();
        if let Some(previous) = state.hovered_node.take() {
            push_ui_action(
                stream.as_deref_mut(),
                entity,
                UiActionSource::new(state, previous),
                window,
                UiActionKind::PointerExit,
                modifiers,
                UiActionPayloadData::Pointer(pointer_facts(
                    pointer,
                    UiPointerButton::None,
                    [0.0, 0.0],
                )),
            );
        }
        popup::triggers(
            state,
            stream.as_deref_mut(),
            &mut popup::PressWitness::default(),
            entity,
            popup::Pointing {
                hovered: None,
                position: None,
                down: None,
            },
            modifiers,
            now,
        );
        if let Some(focused) = state
            .focused_node
            .filter(|&node| control_kind(state.view(), node) == Some(ControlKind::TextInput))
        {
            text_edit::clear_text_composition(state, focused);
        }
        state.pending_paste = None;
        reduce::refresh_pseudo_states(state, None, None);
    }
    Some(WindowAnswer {
        window,
        held: Vec::new(),
        any_focused_input: false,
        candidate_area: None,
        cursor: acacia_window::WindowCursorIcon::default(),
        focus_took: None,
    })
}
