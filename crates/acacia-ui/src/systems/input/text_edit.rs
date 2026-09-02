use acacia_input::raw::{TextComposition, TextInputEvent};

use super::*;

pub(super) fn clear_text_composition(state: &mut UICanvasState) {
    let Some(composition) = state.text_composition.take() else {
        return;
    };
    controls::remove_control_display_shape(state, composition.control);
    // LAYOUT_DIRTY, not just PAINT_DIRTY: dropping the preedit hands the field's
    // display back to its derived state, and that has to be re-shaped by the
    // layout pass before it can be painted.
    state.dom.mark_dirty(
        composition.control,
        DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
    );
}

/// Reports the control's new committed text when this frame changed it. An
/// uncommitted IME preedit never enters the document, so it never reports a
/// change; the text a consumer reads is the text the control holds.
pub(super) fn apply_text_input_frame(
    state: &mut UICanvasState,
    focused: u32,
    events: &[TextInputEvent],
    composition: &TextComposition,
    keys: TextEditKeys,
) -> Option<String> {
    let before = state.dom.direct_text_content(focused);
    let composing = state.text_composition.is_some() || !composition.preedit.is_empty();
    if keys.any() && !composing {
        apply_edit(state, focused, "", keys);
    }

    for event in events {
        match event {
            TextInputEvent::Commit(text) => {
                clear_text_composition(state);
                apply_edit(state, focused, text, TextEditKeys::default());
            }
            TextInputEvent::CompositionDisabled => clear_text_composition(state),
            TextInputEvent::CompositionEnabled | TextInputEvent::Preedit { .. } => {}
        }
    }

    sync_text_composition(state, focused, composition);

    let after = state.dom.direct_text_content(focused);
    if after == before {
        return None;
    }
    Some(after.unwrap_or_default())
}

fn apply_edit(state: &mut UICanvasState, focused: u32, committed: &str, keys: TextEditKeys) {
    let text = state.dom.direct_text_content(focused).unwrap_or_default();
    let (new_text, new_caret) =
        acacia_ui_controls::apply_text_edit(&text, state.caret, committed, keys);
    if new_text != text {
        let text_node = state.dom.set_text_content(focused, new_text);
        state.caret = new_caret;
        state.dom.mark_dirty(
            text_node,
            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        state.dom.nodes[focused as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
    } else if new_caret != state.caret {
        state.caret = new_caret;
        state.dom.mark_dirty(focused, DirtyFlags::PAINT_DIRTY);
    }
}

fn sync_text_composition(state: &mut UICanvasState, focused: u32, composition: &TextComposition) {
    if !composition.enabled || composition.preedit.is_empty() {
        clear_text_composition(state);
        return;
    }

    let committed = state.dom.direct_text_content(focused).unwrap_or_default();
    let existing_anchor = state
        .text_composition
        .as_ref()
        .filter(|active| active.control == focused)
        .map(|active| active.anchor);
    let anchor = acacia_ui_controls::clamp_grapheme_boundary(
        &committed,
        existing_anchor.unwrap_or(state.caret),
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
        state
            .dom
            .mark_dirty(previous.control, DirtyFlags::PAINT_DIRTY);
    }
    controls::remove_control_display_shape(state, focused);
    state
        .dom
        .mark_dirty(focused, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}
