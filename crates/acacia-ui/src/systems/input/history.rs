//! Stepping a text field back and forth through its own edits.

use acacia_ui_controls::TextEditSnapshot;

use super::*;

/// Which way through the history one frame's keys asked to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HistoryIntent {
    Back,
    Forward,
}

/// Take `control` one transaction back or forward, reporting its new committed
/// text when the step changed it.
pub(super) fn apply_history_frame(
    state: &mut MountedUiInstance,
    control: u32,
    intent: Option<HistoryIntent>,
) -> Option<String> {
    let intent = intent?;
    // A composition is uncommitted, so there is no committed state to step to
    // yet. The preedit owns the field until it ends.
    if state.text_composition.is_some() {
        return None;
    }

    let current = TextEditSnapshot::new(
        state.direct_text_content(control).unwrap_or_default(),
        state.selection,
    );
    let history = state.text_history.entry(control).or_default();
    let restored = match intent {
        HistoryIntent::Back => history.undo(current),
        HistoryIntent::Forward => history.redo(current),
    }?;

    // Written straight in: a step through the history is not itself an edit to
    // be recorded, or stepping back could never reach anything.
    let Ok(changed) = state.write_text_at(control, &restored.text) else {
        return None;
    };
    state.selection = restored.selection.clamped(&restored.text);
    state.mark_dirty(control, DirtyFlags::PAINT_DIRTY);
    changed.then_some(restored.text)
}

/// End whatever run of typing `control` had open, so what is typed after
/// focus comes back is a transaction of its own.
pub(super) fn seal_history(state: &mut MountedUiInstance, control: u32) {
    if let Some(history) = state.text_history.get_mut(&control) {
        history.seal();
    }
}
