use acacia_input::raw::{TextComposition, TextInputEvent};

use super::*;

pub(super) fn clear_text_composition(state: &mut MountedUiInstance) {
    let Some(composition) = state.text_composition.take() else {
        return;
    };
    controls::remove_control_display_shape(state, composition.control);
    // LAYOUT_DIRTY, not just PAINT_DIRTY: dropping the preedit hands the field's
    // display back to its derived state, and that has to be re-shaped by the
    // layout pass before it can be painted. STYLE_DIRTY with it, because an
    // empty field with the preedit gone is showing its placeholder again, which
    // is something rules select on.
    state.mark_dirty(
        composition.control,
        DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::STYLE_DIRTY,
    );
}

/// Tell `window` what its text input is doing: whether an input method should
/// be capturing keys at all, and where it composes when it is.
///
/// Every window composes for itself, so the answer is asked of the state that
/// window holds and the commands name it. This is what makes committed
/// characters flow to a focused input in a shipped build; it is a no-op in
/// headless tests that inject text directly. Only a command that changes
/// something is queued, so a window that is already in the state asked for is
/// not told again every frame.
pub(super) fn sync_window_text_input(
    world: &mut acacia_ecs::World,
    window: acacia_window::WindowId,
    any_focused_input: bool,
    candidate_area: Option<acacia_window::WindowCandidateArea>,
) {
    let current_text_state = {
        let windows = world.get_resource::<acacia_window::Windows>();
        let current = windows.as_deref().and_then(|windows| {
            windows
                .get(window)
                .map(|state| (state.text_input_enabled, state.ime_candidate_area))
        });
        drop(windows);
        current
    };
    let fallback_text_state = {
        let state = world.get_resource::<acacia_window::WindowState>();
        let current = state
            .as_deref()
            .filter(|state| state.id == window)
            .map(|state| (state.text_input_enabled, state.ime_candidate_area));
        drop(state);
        current
    };
    let (current_text_input, current_candidate_area) = current_text_state
        .or(fallback_text_state)
        .unwrap_or((false, None));
    if current_text_input != any_focused_input || current_candidate_area != candidate_area {
        if let Some(commands) = world.get_resource_mut::<acacia_window::WindowCommands>() {
            if current_text_input != any_focused_input {
                commands.set_text_input_enabled_for(window, any_focused_input);
            }
            // A field that is gone hands back no area: the platform forgets
            // where it was composing rather than keeping a stale caret.
            if current_candidate_area != candidate_area {
                commands.set_ime_candidate_area_for(window, candidate_area);
            }
        }
    }
}

/// Where the platform stands its candidate window for `control`: the caret the
/// field paints, in that window's physical pixels.
///
/// An input method puts its candidates against the text being composed rather
/// than against the field, so the area it is handed is the caret itself. The
/// geometry is the one the last paint used, which is the caret the person
/// composing is looking at.
pub(super) fn candidate_area(
    state: &MountedUiInstance,
    control: u32,
    scale: f32,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UiScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<acacia_window::WindowCandidateArea> {
    let caret = controls::text_input_caret_rect(state, control)?;
    let corner = |x: f32, y: f32| {
        window_position_from_canvas(state, [x, y], sizes, preview, runtime_viewport)
    };
    let top_left = corner(caret.x, caret.y)?;
    let bottom_right = corner(caret.x + caret.width, caret.y + caret.height)?;
    Some(acacia_window::WindowCandidateArea {
        x: top_left[0] * scale,
        y: top_left[1] * scale,
        width: (bottom_right[0] - top_left[0]) * scale,
        height: (bottom_right[1] - top_left[1]) * scale,
    })
}

/// Seat `control`'s caret at the source position the pointer is over, in that
/// canvas's coordinates. `extend` keeps the selection's anchor, so a drag grows
/// the range the press that started it collapsed.
///
/// `select` is the authored `user-select` policy where the press landed, and it
/// decides what a pointer may do to the selection at all: `none` seats the
/// caret and never grows a range out of it, `all` takes the whole value on the
/// press, and the rest select by pointer as written.
pub(super) fn place_caret(
    state: &mut MountedUiInstance,
    control: u32,
    position: [f32; 2],
    extend: bool,
    select: UserSelect,
) {
    // While an IME composition is open the field displays preedit that is not
    // in its committed text, so a position in what is displayed names nothing
    // the selection can hold. The composition owns the caret until it ends.
    if state.text_composition.is_some() {
        return;
    }
    match select {
        // Refusing selection is not refusing editing: the press still seats a
        // caret, and nothing after it grows a range.
        UserSelect::None if extend => return,
        // The whole value at once, and holding the button does not whittle it
        // back down.
        UserSelect::All => {
            if !extend {
                select_whole_value(state, control);
            }
            return;
        }
        _ => {}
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

/// Select everything `control` holds, which is what one press means where the
/// author asked for `user-select: all`.
fn select_whole_value(state: &mut MountedUiInstance, control: u32) {
    let end = state.direct_text_content(control).unwrap_or_default().len();
    let selection = TextSelection::new(0, end, acacia_ui_text::TextAffinity::Downstream);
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

    let selection = composition.selection.map(|(start, end)| {
        (
            acacia_ui_controls::clamp_grapheme_boundary(&composition.preedit, start),
            acacia_ui_controls::clamp_grapheme_boundary(&composition.preedit, end),
        )
    });
    let next = UiTextComposition {
        control: focused,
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
    // A field with a preedit displays the preedit, so an empty one has stopped
    // showing its placeholder.
    state.mark_dirty(
        focused,
        DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::STYLE_DIRTY,
    );
}
