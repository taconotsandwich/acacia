use crate::{MountedUIInstance, UIActionSink};
use acacia_core::Entity;
use acacia_ui_api::UIActionModifiers;

pub fn flush(state: &mut MountedUIInstance, stream: &mut UIActionSink<'_>, canvas: Entity) {
    let arrival = state.take_focus_arrival();
    let Some(pending) = state.pending_focus.take() else {
        return;
    };
    let next = pending.next.as_ref().map(|source| source.element);
    let current = state.focused_node.map(|node| state.identify(node));
    if next != current || pending.previous.as_ref().map(|source| source.element) == next {
        return;
    }
    // An explicit navigation or focus command may already have published the
    // same restoration while materializing its target. Keep one focus event.
    if next.is_some() && arrival == next {
        return;
    }
    super::focus::flush_field_commit(
        state,
        Some(stream),
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
    );
    super::focus::push_focus_change(
        state,
        Some(stream),
        canvas,
        state.target_window,
        UIActionModifiers::EMPTY,
        pending.previous,
        pending.next,
    );
}
