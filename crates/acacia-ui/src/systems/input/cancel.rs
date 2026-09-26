use acacia_ui_api::UiActionModifiers;

use super::frame::RoutedFrame;
use super::system::WindowAnswer;
use super::*;

/// Whether `window`'s input this frame is cancelled rather than routed: it
/// lost focus. A window that merely lacks focus is still routed, so the
/// pointer hovers it as Slint's does.
pub(super) fn required(world: &World, window: WindowId) -> bool {
    world
        .get_resource::<acacia_window::WindowInputFrames>()
        .and_then(|frames| frames.get(window).map(|frame| frame.focus_lost()))
        .unwrap_or(false)
}

/// Focus loss releases the backend's buttons to avoid stuck input. Those edges
/// cancel the interactions they held; they never complete a click or a drop.
/// The pointer has gone nowhere, so what it is over stays hovered, as Slint
/// keeps it through focus loss.
pub(super) fn window(
    world: &World,
    window: WindowId,
    canvases: &[acacia_core::Entity],
    modifiers: UiActionModifiers,
) -> Option<WindowAnswer> {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let mut store = resources.borrow_mut::<UiDocumentStore>()?;
    let mut captures = resources.borrow_mut::<UiPointerCapture>()?;
    captures.retain(|held_on, _, _| held_on != window);
    let mut cursor = None;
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
        if let Some(focused) = state
            .focused_node
            .filter(|&node| control_kind(state.view(), node) == Some(ControlKind::TextInput))
        {
            text_edit::clear_text_composition(state, focused);
        }
        state.pending_paste = None;
        let hovered = state.hovered_node;
        reduce::refresh_pseudo_states(state, hovered, None);
        // The topmost canvas the pointer is over keeps stating its shape.
        if cursor.is_none() {
            cursor = hovered.map(|node| super::window::cursor_icon(state, node));
        }
    }
    Some(WindowAnswer {
        window,
        held: Vec::new(),
        any_focused_input: false,
        candidate_area: None,
        cursor: cursor.unwrap_or_default(),
        focus_took: None,
        scrolled: false,
    })
}
