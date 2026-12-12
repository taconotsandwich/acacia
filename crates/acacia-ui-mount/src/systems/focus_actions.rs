use crate::{MountedUiInstance, UiActionSink};
use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiEventId, UiEventPhase};

pub fn flush(state: &mut MountedUiInstance, stream: &mut UiActionSink<'_>, canvas: Entity) {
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
    if stream
        .current_frame_actions()
        .iter()
        .rev()
        .find(|record| {
            record.canvas == canvas
                && matches!(
                    record.event.what(),
                    (UiEventId::Focus, UiEventPhase::Start) | (UiEventId::Focus, UiEventPhase::End)
                )
        })
        .is_some_and(|record| {
            record.event.what() == (UiEventId::Focus, UiEventPhase::Start) && Some(record.event.source) == next
        })
    {
        return;
    }
    super::focus::flush_field_commit(
        state,
        Some(stream),
        canvas,
        state.target_window,
        UiActionModifiers::EMPTY,
    );
    super::focus::push_focus_change(
        state,
        Some(stream),
        canvas,
        state.target_window,
        UiActionModifiers::EMPTY,
        pending.previous,
        pending.next,
    );
}
