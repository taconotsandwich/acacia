use acacia_ui_text::{TextComposition, TextFieldChange};
use acacia_window::{WindowComposition, WindowTextEvent};

use super::*;

/// The focused field someone has typed into, and the text its binding asked it
/// to show since.
///
/// Typing into a Slint field ends its binding, and the field takes its bound
/// text again only while it is not focused, so what a person typed -- and
/// committed -- stays as they typed it until they leave the field. A binding
/// written meanwhile waits here instead of replacing it. A focused field
/// nobody has typed into still follows its binding, as Slint's does.
pub(crate) struct TypedField {
    pub(crate) control: u32,
    pub(crate) bound: Option<String>,
}

/// Ask `control` for one thing and carry out what it answers.
///
/// Every native edit runs through here: the field states what the operation did
/// to it, and this spends what that costs -- the value written where it lives,
/// the derived shape dropped when the display changed, and the dirty flags the
/// change earned. What it reports is what the field reported, so a caller reads
/// the new committed text off `value` and what was handed over off `copied`.
pub(super) fn apply_op(
    state: &mut MountedUiInstance,
    control: u32,
    op: TextFieldOp<'_>,
) -> TextFieldChange {
    let policy = controls::text_field_policy(state, control);
    let value = state.direct_text_content(control).unwrap_or_default();
    let change = state.text_field_mut(control).apply(&value, policy, op);
    settle(state, control, change)
}

/// Spend what one change costs the frame, and hand it back for the caller to
/// read.
pub(super) fn settle(
    state: &mut MountedUiInstance,
    control: u32,
    change: TextFieldChange,
) -> TextFieldChange {
    if change.composition_moved {
        state.structural_readers.input_changed(control);
        controls::remove_control_display_shape(state, control);
        // LAYOUT_DIRTY, not just PAINT_DIRTY: a preedit that arrived or went
        // hands the field's display to something else, and that has to be
        // re-shaped by the layout pass before it can be painted. STYLE_DIRTY
        // with it, because a preedit is what stops an empty field showing its
        // placeholder, which is something rules select on.
        state.mark_dirty(
            control,
            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::STYLE_DIRTY,
        );
    }
    match &change.value {
        // The field refuses an edit it cannot store before making it, so the
        // slot this writes to is one the document has.
        Some(value) => {
            let _ = state.write_text_at(control, value);
            // What is typed into the focused field is the person's own, and
            // it stays in front of them until focus leaves.
            if state.focused_node == Some(control)
                && !state
                    .typed_field
                    .as_ref()
                    .is_some_and(|typed| typed.control == control)
            {
                state.typed_field = Some(TypedField {
                    control,
                    bound: None,
                });
            }
        }
        None if change.selection_moved => state.mark_dirty(control, DirtyFlags::PAINT_DIRTY),
        None => {}
    }
    change
}

/// Abandon whatever `control` was composing.
pub(super) fn clear_text_composition(state: &mut MountedUiInstance, control: u32) {
    apply_op(state, control, TextFieldOp::Compose(None));
}

/// Ask `control` for one thing, reporting only its new committed text.
pub(super) fn edit(
    state: &mut MountedUiInstance,
    control: u32,
    op: TextFieldOp<'_>,
) -> Option<String> {
    apply_op(state, control, op).value
}

/// Take focus away from `control`: the run of typing it had open ends, nothing
/// stays selected, and whatever it was composing is abandoned. What it can be
/// stepped back through survives, because a field focused again is the same
/// field.
///
/// A field that was typed into shows what its binding asked for meanwhile, as
/// Slint's field takes its bound text back once it is no longer focused.
pub(super) fn blur_field(state: &mut MountedUiInstance, control: u32) {
    leave_field(state, control, TextFieldState::blur);
}

/// Take focus away from `control` until a modal scope hands it back: the
/// field is left the way [`blur_field`] leaves it, except that its selection
/// and caret stay for [`resume_field`].
pub(super) fn set_aside_field(state: &mut MountedUiInstance, control: u32) {
    leave_field(state, control, TextFieldState::set_aside);
}

fn leave_field(
    state: &mut MountedUiInstance,
    control: u32,
    leave: fn(&mut TextFieldState) -> TextFieldChange,
) {
    controls::field_variant::finish_number(state, control);
    if let Some(TypedField {
        bound: Some(text), ..
    }) = state.typed_field.take_if(|typed| typed.control == control)
    {
        let _ = state.write_text_at(control, &text);
    }
    let Some(field) = state.text_fields.get_mut(&control) else {
        return;
    };
    let change = leave(field);
    settle(state, control, change);
}

/// Hand focus back to `control` with the selection and caret
/// [`set_aside_field`] kept, inside whatever text it holds now.
pub(super) fn resume_field(state: &mut MountedUiInstance, control: u32) {
    let value = state.direct_text_content(control).unwrap_or_default();
    let Some(field) = state.text_fields.get_mut(&control) else {
        return;
    };
    let change = field.resume(&value);
    settle(state, control, change);
}

/// Tell `window` what its text input is doing: whether an input method should
/// be capturing keys at all, and where it composes when it is.
///
/// Every window composes for itself, so the answer is asked of the state that
/// window holds and the commands name it. The window's state takes the answer
/// at once, in the frame focus moved in, so whatever runs after input in that
/// frame -- a script deciding whether a key belongs to a field -- reads the
/// focus the press just gave. The platform carries the commands out only once
/// the frame is done, which is when its input method starts or stops
/// capturing. Only a command that changes something is queued, so a window
/// that is already in the state asked for is not told again every frame.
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
    if current_text_input == any_focused_input && current_candidate_area == candidate_area {
        return;
    }
    let record = |state: &mut acacia_window::WindowState| {
        state.text_input_enabled = any_focused_input;
        state.ime_candidate_area = candidate_area;
    };
    if let Some(windows) = world.get_resource_mut::<acacia_window::Windows>() {
        if let Some(state) = windows.get_mut(window) {
            record(state);
        }
    }
    if let Some(state) = world.get_resource_mut::<acacia_window::WindowState>() {
        if state.id == window {
            record(state);
        }
    }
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
    let op = match select {
        // Refusing selection is not refusing editing: the press still seats a
        // caret, and nothing after it grows a range.
        UserSelect::None if extend => return,
        // The whole value at once, and holding the button does not whittle it
        // back down.
        UserSelect::All if extend => return,
        UserSelect::All => TextFieldOp::SelectAll,
        _ => {
            let Some(hit) = controls::text_input_hit(state, control, position) else {
                return;
            };
            TextFieldOp::Place {
                offset: hit.offset,
                affinity: hit.affinity,
                extend,
            }
        }
    };
    apply_op(state, control, op);
}

/// Reports the control's new committed text when this step changed it. An
/// uncommitted IME preedit never enters the document, so it never reports a
/// change; the text a consumer reads is the text the control holds.
///
/// The step's text arrived before its key, so the text goes in first.
pub(super) fn apply_text_input_frame(
    state: &mut MountedUiInstance,
    focused: u32,
    events: &[WindowTextEvent],
    composition: &WindowComposition,
    mut keys: TextEditKeys,
) -> Option<String> {
    let before = state.direct_text_content(focused);
    for event in events {
        match event {
            WindowTextEvent::Committed(text) => {
                apply_op(state, focused, TextFieldOp::Commit(text));
            }
            WindowTextEvent::CompositionEnded => clear_text_composition(state, focused),
            WindowTextEvent::CompositionStarted | WindowTextEvent::CompositionUpdated { .. } => {}
        }
    }

    // A composition still open is not also a time for editing keys: the
    // preedit owns the field, and the field cannot know that until it is
    // told.
    let composing = state
        .text_field(focused)
        .is_some_and(TextFieldState::is_composing)
        || !composition.preedit().is_empty();
    if !composing {
        if controls::field_variant::is_multiline(state.view(), focused) && (keys.up || keys.down) {
            if let Some(hit) = controls::vertical_text_hit(state, focused, keys.down) {
                apply_op(
                    state,
                    focused,
                    TextFieldOp::Place {
                        offset: hit.offset,
                        affinity: hit.affinity,
                        extend: keys.extend,
                    },
                );
                keys.up = false;
                keys.down = false;
            }
        }
        apply_op(state, focused, TextFieldOp::Keys(keys));
    }

    sync_text_composition(state, focused, composition);

    let after = state.direct_text_content(focused);
    (after != before).then(|| after.unwrap_or_default())
}

/// Hand the platform's composition state to the field, which is the only place
/// a preedit is kept.
fn sync_text_composition(
    state: &mut MountedUiInstance,
    focused: u32,
    composition: &WindowComposition,
) {
    if !composition.is_active() || composition.preedit().is_empty() {
        clear_text_composition(state, focused);
        return;
    }
    let next = TextComposition::new(composition.preedit().to_owned(), composition.selection());
    apply_op(state, focused, TextFieldOp::Compose(Some(&next)));
}
