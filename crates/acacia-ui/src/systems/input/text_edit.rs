use acacia_input::raw::{TextComposition, TextInputEvent};

use super::*;

pub(super) fn clear_text_composition(state: &mut MountedUiInstance) {
    let Some(composition) = state.text_composition.take() else {
        return;
    };
    controls::remove_control_display_shape(state, composition.control);
    // LAYOUT_DIRTY, not just PAINT_DIRTY: dropping the preedit hands the field's
    // display back to its derived state, and that has to be re-shaped by the
    // layout pass before it can be painted.
    state.mark_dirty(
        composition.control,
        DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

/// Seat `control`'s caret at the source position the pointer is over, in that
/// canvas's coordinates. `extend` keeps the selection's anchor, so a drag grows
/// the range the press that started it collapsed.
pub(super) fn place_caret(
    state: &mut MountedUiInstance,
    control: u32,
    position: [f32; 2],
    extend: bool,
) {
    // While an IME composition is open the field displays preedit that is not
    // in its committed text, so a position in what is displayed names nothing
    // the selection can hold. The composition owns the caret until it ends.
    if state.text_composition.is_some() {
        return;
    }
    let Some(hit) = controls::text_input_hit(state, control, position) else {
        return;
    };
    let mut selection = state.selection;
    selection.place(hit.offset, hit.affinity, extend);
    if selection == state.selection {
        return;
    }
    state.selection = selection;
    state.mark_dirty(control, DirtyFlags::PAINT_DIRTY);
}

/// Reports the control's new committed text when this frame changed it. An
/// uncommitted IME preedit never enters the document, so it never reports a
/// change; the text a consumer reads is the text the control holds.
pub(super) fn apply_text_input_frame(
    state: &mut MountedUiInstance,
    focused: u32,
    events: &[TextInputEvent],
    composition: &TextComposition,
    keys: TextEditKeys,
    policy: TextFieldPolicy,
) -> Option<String> {
    let before = state.direct_text_content(focused);
    let composing = state.text_composition.is_some() || !composition.preedit.is_empty();
    if keys.any() && !composing {
        // Removing a range is one edit however it was selected; removing what
        // nothing selected is a keystroke, and joins the keystrokes around it.
        let kind = atomic_unless_collapsed(state, TextEditKind::Deleting);
        apply_edit(state, focused, "", keys, policy, kind);
    }

    for event in events {
        match event {
            TextInputEvent::Commit(text) => {
                // Text that ends a composition is the IME's word rather than a
                // keystroke: one edit, however many characters it carries.
                let kind = if state.text_composition.is_some() {
                    TextEditKind::Atomic
                } else {
                    atomic_unless_collapsed(state, TextEditKind::Typing)
                };
                clear_text_composition(state);
                apply_edit(state, focused, text, TextEditKeys::default(), policy, kind);
            }
            TextInputEvent::CompositionDisabled => clear_text_composition(state),
            TextInputEvent::CompositionEnabled | TextInputEvent::Preedit { .. } => {}
        }
    }

    sync_text_composition(state, focused, composition);

    let after = state.direct_text_content(focused);
    if after == before {
        return None;
    }
    Some(after.unwrap_or_default())
}

/// `kind` when the field has nothing selected, and one atomic edit when it has:
/// replacing a range is a single act whatever key asked for it.
fn atomic_unless_collapsed(state: &MountedUiInstance, kind: TextEditKind) -> TextEditKind {
    if state.selection.is_empty() {
        kind
    } else {
        TextEditKind::Atomic
    }
}

fn apply_edit(
    state: &mut MountedUiInstance,
    focused: u32,
    committed: &str,
    keys: TextEditKeys,
    policy: TextFieldPolicy,
    kind: TextEditKind,
) {
    let text = state.direct_text_content(focused).unwrap_or_default();
    let (new_text, new_selection) =
        acacia_ui_controls::apply_text_edit(&text, state.selection, committed, keys, policy);
    commit_text_edit(state, focused, new_text, new_selection, kind);
}

/// Store an edit's result on the control, reporting whether its committed text
/// changed. A change is recorded in the control's history first, so the state
/// it replaced is one a step back can return to.
pub(super) fn commit_text_edit(
    state: &mut MountedUiInstance,
    focused: u32,
    new_text: String,
    new_selection: TextSelection,
    kind: TextEditKind,
) -> bool {
    let text = state.direct_text_content(focused).unwrap_or_default();
    if new_text != text {
        // The write goes to the control's own text slot and marks what it
        // costs; a control with mixed content has no slot and keeps what was
        // authored, so the caret does not move either.
        if state.write_text_at(focused, &new_text).is_err() {
            return false;
        }
        let before = acacia_ui_controls::TextEditSnapshot::new(text, state.selection);
        state
            .text_history
            .entry(focused)
            .or_default()
            .record(&before, new_selection.caret(), kind);
        state.selection = new_selection;
        return true;
    }
    if new_selection != state.selection {
        // Moving the caret or growing the selection repaints the control's own
        // chrome; the text it stands in is untouched.
        state.selection = new_selection;
        state.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
    }
    false
}

fn sync_text_composition(
    state: &mut MountedUiInstance,
    focused: u32,
    composition: &TextComposition,
) {
    if !composition.enabled || composition.preedit.is_empty() {
        clear_text_composition(state);
        return;
    }

    let committed = state.direct_text_content(focused).unwrap_or_default();
    let existing_anchor = state
        .text_composition
        .as_ref()
        .filter(|active| active.control == focused)
        .map(|active| active.anchor);
    let anchor = acacia_ui_controls::clamp_grapheme_boundary(
        &committed,
        existing_anchor.unwrap_or_else(|| state.selection.caret()),
    );
    let selection = composition.selection.map(|(start, end)| {
        (
            acacia_ui_controls::clamp_grapheme_boundary(&composition.preedit, start),
            acacia_ui_controls::clamp_grapheme_boundary(&composition.preedit, end),
        )
    });
    let next = UiTextComposition {
        control: focused,
        anchor,
        preedit: composition.preedit.clone(),
        selection,
    };
    if state.text_composition.as_ref() == Some(&next) {
        return;
    }

    if let Some(previous) = state.text_composition.replace(next) {
        controls::remove_control_display_shape(state, previous.control);
        state.mark_dirty(previous.control, DirtyFlags::PAINT_DIRTY);
    }
    controls::remove_control_display_shape(state, focused);
    state.mark_dirty(focused, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}
