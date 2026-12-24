use acacia_input_core::raw::TextInputPurpose;
use acacia_text::TextComposition;

use super::*;
use acacia_ui_mount::systems::controls::field_edit::{apply_op, clear_text_composition};

/// State the UI's claim on `window`'s text input: an input method should be
/// capturing keys while one of the window's fields has focus, composing at
/// `candidate_area`.
///
/// Every window composes for itself, so the claim names the window. The claim
/// is the UI's alone: a field losing focus releases it, and the window keeps
/// taking text while the game still claims it. The window's state takes the
/// answer at once, in the frame focus moved in, so whatever runs after input in
/// that frame -- a script deciding whether a key belongs to a field -- reads
/// the focus the press just gave.
/// Infer semantic [`TextInputPurpose`] from HTML `<input>`/`<textarea>` `type` or `inputmode`.
pub fn element_text_input_purpose(view: UITreeView<'_, '_>, control: Entity) -> TextInputPurpose {
    if view
        .value(control, "type")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("password"))
    {
        return TextInputPurpose::Password;
    }
    if let Some(mode) = view.value(control, "inputmode").map(|s| s.trim().to_ascii_lowercase()) {
        return match mode.as_str() {
            "numeric" => TextInputPurpose::Number,
            "decimal" => TextInputPurpose::Decimal,
            "tel" => TextInputPurpose::Phone,
            "email" => TextInputPurpose::Email,
            "url" => TextInputPurpose::Url,
            "search" => TextInputPurpose::Search,
            _ => TextInputPurpose::Text,
        };
    }
    if let Some(kind) = view.value(control, "type").map(|s| s.trim().to_ascii_lowercase()) {
        return match kind.as_str() {
            "number" => TextInputPurpose::Number,
            "email" => TextInputPurpose::Email,
            "url" => TextInputPurpose::Url,
            "search" => TextInputPurpose::Search,
            "tel" => TextInputPurpose::Phone,
            _ => TextInputPurpose::Text,
        };
    }
    TextInputPurpose::Text
}

pub(super) fn sync_window_text_input(
    world: &mut acacia_ecs::World,
    window: acacia_window::WindowId,
    any_focused_input: bool,
    candidate_area: Option<acacia_core::Rect>,
    purpose: TextInputPurpose,
) {
    let claim = any_focused_input.then_some(acacia_window::TextInputClaim {
        candidate_area,
        purpose,
    });
    acacia_window::claim_text_input(world, window, acacia_window::TextInputOwner::UI, claim);
}

/// Where the platform stands its candidate window for `control`: the caret the
/// field paints, in that window's physical pixels.
///
/// An input method puts its candidates against the text being composed rather
/// than against the field, so the area it is handed is the caret itself. The
/// geometry is the one the last paint used, which is the caret the person
/// composing is looking at.
pub(super) fn candidate_area(
    world: &World,
    state: &MountedUIInstance,
    control: Entity,
    scale: f32,
    sizes: &HashMap<WindowId, (f32, f32)>,
    preview: Option<&UIScreenCameraAuthoringPreview>,
    runtime_viewport: Option<[f32; 4]>,
) -> Option<acacia_core::Rect> {
    let caret = controls::text_input_caret_rect(world, state, control)?;
    let corner = |x: f32, y: f32| window_position_from_canvas(state, [x, y], sizes, preview, runtime_viewport);
    let top_left = corner(caret.x, caret.y)?;
    let bottom_right = corner(caret.x + caret.width, caret.y + caret.height)?;
    Some(acacia_core::Rect {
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
    world: &mut World,
    state: &mut MountedUIInstance,
    control: Entity,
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
            let Some(hit) = controls::text_input_hit(world, state, control, position) else {
                return;
            };
            TextFieldOp::Place {
                offset: hit.offset,
                affinity: hit.affinity,
                extend,
            }
        }
    };
    apply_op(world, state, control, op);
}

/// Reports the control's new committed text when this step changed it. An
/// uncommitted IME preedit never enters the document, so it never reports a
/// change; the text a consumer reads is the text the control holds.
///
/// The step's text arrived before its key, so the text goes in first.
pub(super) fn apply_text_input_frame(
    world: &mut World,
    state: &mut MountedUIInstance,
    focused: Entity,
    events: &[UIInputTextEvent],
    composition: &UIInputComposition,
    keys: TextEditKeys,
    cancel_composition: bool,
) -> Option<String> {
    let before = state.direct_text_content(world, focused);
    for event in events {
        match event {
            UIInputTextEvent::Committed(text) | UIInputTextEvent::KeyText(text) => {
                apply_op(world, state, focused, TextFieldOp::Commit(text));
            }
            UIInputTextEvent::CompositionEnded => clear_text_composition(world, state, focused),
            UIInputTextEvent::CompositionStarted | UIInputTextEvent::CompositionUpdated { .. } => {}
        }
    }

    if cancel_composition {
        clear_text_composition(world, state, focused);
        let after = state.direct_text_content(world, focused);
        return (after != before).then(|| after.unwrap_or_default());
    }

    // A composition still open is not also a time for editing keys: the
    // preedit owns the field, and the field cannot know that until it is
    // told.
    let composing = state
        .text_field(world, focused)
        .as_deref()
        .is_some_and(TextFieldState::is_composing)
        || !composition.preedit.is_empty();
    if !composing {
        apply_edit_keys(world, state, focused, keys);
    }

    sync_text_composition(world, state, focused, composition);

    let after = state.direct_text_content(world, focused);
    (after != before).then(|| after.unwrap_or_default())
}

/// Make the edits `keys` ask for at `focused`'s caret: Up and Down move it a
/// line in a multi-line field, to where it stands on the next line.
fn apply_edit_keys(world: &mut World, state: &mut MountedUIInstance, focused: Entity, mut keys: TextEditKeys) {
    let multiline = {
        let views = UIWorldViews::new(world);
        controls::field_variant::is_multiline(views.tree(state), focused)
    };
    if multiline
        && (keys.up || keys.down)
        && let Some(hit) = controls::vertical_text_hit(world, state, focused, keys.down)
    {
        apply_op(
            world,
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
    apply_op(world, state, focused, TextFieldOp::Keys(keys));
}

/// Hand the platform's composition state to the field, which is the only place
/// a preedit is kept.
fn sync_text_composition(
    world: &mut World,
    state: &mut MountedUIInstance,
    focused: Entity,
    composition: &UIInputComposition,
) {
    if !composition.active || composition.preedit.is_empty() {
        clear_text_composition(world, state, focused);
        return;
    }
    let next = TextComposition::new(composition.preedit.clone(), composition.selection);
    apply_op(world, state, focused, TextFieldOp::Compose(Some(&next)));
}
