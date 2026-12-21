//! The one path a native text field's state changes through.
//!
//! Keys, the clipboard, an input method, a script and a focus move all edit a
//! field, and each edit costs the same: the value written where it lives, the
//! derived shape dropped, the dirty flags earned. Focus moves need it as much
//! as keys do, so it lives with the controls rather than with input.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::{TextFieldChange, TextFieldOp, TextFieldState, TextSelection};
use acacia_ui_layout::DirtyFlags;

use crate::action_events::UIActionSource;
use crate::components::UIControlState;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;
use crate::mounted::interaction::{FieldCommit, FocusedFieldCommit, PendingTextSelection, TypedField};

/// Ask `control` for one thing and carry out what it answers.
///
/// Every native edit runs through here: the field states what the operation did
/// to it, and this spends what that costs -- the value written where it lives,
/// the derived shape dropped when the display changed, and the dirty flags the
/// change earned. What it reports is what the field reported, so a caller reads
/// the new committed text off `value` and what was handed over off `copied`.
pub fn apply_op(
    world: &mut World,
    state: &mut MountedUIInstance,
    control: Entity,
    op: TextFieldOp<'_>,
) -> TextFieldChange {
    let policy = super::text_field_policy(world, state, control);
    let value = state.direct_text_content(world, control).unwrap_or_default();
    let before = state
        .text_field(world, control)
        .as_deref()
        .map_or_else(TextSelection::default, TextFieldState::selection);
    let Some(change) = world.get_component_mut::<UIControlState>(control).map(|c| {
        c.text_field
            .get_or_insert_with(TextFieldState::default)
            .apply(&value, policy, op)
    }) else {
        return TextFieldChange::default();
    };
    if change.selection_moved {
        let edited = change.value.is_some();
        let id = state.identify(control);
        match state
            .pending_text_selections
            .iter_mut()
            .find(|pending| pending.control == control)
        {
            Some(pending) => {
                pending.id = id;
                pending.edited |= edited;
            }
            None => state.pending_text_selections.push(PendingTextSelection {
                control,
                id,
                before,
                edited,
            }),
        }
    }
    settle(world, state, control, change)
}

/// Spend what one change costs the frame, and hand it back for the caller to
/// read.
fn settle(
    world: &mut World,
    state: &mut MountedUIInstance,
    control: Entity,
    change: TextFieldChange,
) -> TextFieldChange {
    if change.composition_moved {
        state.structural_readers.input_changed(control);
        super::remove_control_display_shape(world, state, control);
        // LAYOUT_DIRTY, not just PAINT_DIRTY: a preedit that arrived or went
        // hands the field's display to something else, and that has to be
        // re-shaped by the layout pass before it can be painted. STYLE_DIRTY
        // with it, because a preedit is what stops an empty field showing its
        // placeholder, which is something rules select on.
        state.mark_dirty_slot(
            world,
            control,
            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::STYLE_DIRTY,
        );
    }
    match &change.value {
        // The field refuses an edit it cannot store before making it, so the
        // slot this writes to is one the document has.
        Some(value) => {
            let _ = state.write_text_slot(world, control, value);
            // What is typed into the focused field is the person's own, and
            // it stays in front of them until focus leaves.
            if state.focused_node == Some(control)
                && !state.typed_field.as_ref().is_some_and(|typed| typed.control == control)
            {
                state.typed_field = Some(TypedField { control, bound: None });
            }
        }
        None if change.selection_moved => {
            state.mark_dirty_slot(world, control, DirtyFlags::PAINT_DIRTY);
        }
        None => {}
    }
    change
}

/// Abandon whatever `control` was composing.
pub fn clear_text_composition(world: &mut World, state: &mut MountedUIInstance, control: Entity) {
    apply_op(world, state, control, TextFieldOp::Compose(None));
}

/// Ask `control` for one thing, reporting only its new committed text.
pub fn edit(world: &mut World, state: &mut MountedUIInstance, control: Entity, op: TextFieldOp<'_>) -> Option<String> {
    apply_op(world, state, control, op).value
}

/// Take focus away from `control`: the run of typing it had open ends, nothing
/// stays selected, and whatever it was composing is abandoned. What it can be
/// stepped back through survives, because a field focused again is the same
/// field.
///
/// A field that was typed into shows what its binding asked for meanwhile, as
/// Slint's field takes its bound text back once it is no longer focused.
pub(crate) fn blur_field(world: &mut World, state: &mut MountedUIInstance, control: Entity) {
    leave_field(world, state, control, TextFieldState::blur);
}

/// Take focus away from `control` until a modal scope hands it back: the
/// field is left the way [`blur_field`] leaves it, except that its selection
/// and caret stay for [`resume_field`].
pub(crate) fn set_aside_field(world: &mut World, state: &mut MountedUIInstance, control: Entity) {
    leave_field(world, state, control, TextFieldState::set_aside);
}

/// Record what `control` holds as it gains focus: the value its first
/// `change` is measured against.
pub(crate) fn capture_focused_commit(world: &World, state: &mut MountedUIInstance, control: Entity) {
    let is_text = {
        let views = UIWorldViews::new(world);
        super::control_kind(views.tree(state), control) == Some(super::ControlKind::TextInput)
    };
    if !is_text {
        return;
    }
    let (committed_text, committed_number) = field_value(world, state, control);
    state.focused_field_commit = Some(FocusedFieldCommit {
        control,
        committed_text,
        committed_number,
    });
}

/// Take what `control` holds now as committed, when it is the focused field,
/// so a write that publishes its own `change` (or none, being programmatic)
/// leaves nothing for the next commit to report.
pub fn sync_committed_baseline(world: &World, state: &mut MountedUIInstance, control: Entity) {
    if state
        .focused_field_commit
        .as_ref()
        .is_some_and(|commit| commit.control == control)
    {
        capture_focused_commit(world, state, control);
    }
}

/// Commit the focused field `control`: what it holds that differs from its
/// last commit becomes the new commit and is returned for publishing as
/// `change` (HTML: a text control commits on Enter and on losing focus).
pub fn commit_focused_field(world: &World, state: &mut MountedUIInstance, control: Entity) -> Option<FieldCommit> {
    if !state
        .focused_field_commit
        .as_ref()
        .is_some_and(|commit| commit.control == control)
    {
        return None;
    }
    let (text, number) = field_value(world, state, control);
    let source = UIActionSource::new(world, state, control);
    let baseline = state.focused_field_commit.as_mut()?;
    let text_changed = text != baseline.committed_text;
    let number_changed = number != baseline.committed_number;
    if !text_changed && !number_changed {
        return None;
    }
    baseline.committed_text.clone_from(&text);
    baseline.committed_number = number;
    Some(FieldCommit {
        control,
        source,
        text: text_changed.then_some(text),
        number: number.filter(|_| number_changed),
    })
}

/// The text `control` holds, and its number when it is a numeric field.
fn field_value(world: &World, state: &MountedUIInstance, control: Entity) -> (String, Option<f32>) {
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let text = view.direct_text_content(control).unwrap_or_default();
    let number = super::field_variant::is_numeric(view, control).then(|| super::control_value(view, control));
    (text, number)
}

fn leave_field(
    world: &mut World,
    state: &mut MountedUIInstance,
    control: Entity,
    leave: fn(&mut TextFieldState) -> TextFieldChange,
) {
    super::field_variant::finish_number(world, state, control);
    // The commit is read before bound text queued while typing is written
    // back, so the `change` a blur publishes carries what was typed.
    if let Some(commit) = commit_focused_field(world, state, control) {
        state.pending_field_commit = Some(commit);
    }
    state.focused_field_commit.take_if(|commit| commit.control == control);
    if let Some(TypedField { bound: Some(text), .. }) = state.typed_field.take_if(|typed| typed.control == control) {
        let _ = state.write_text_slot(world, control, &text);
    }
    let Some(change) = world
        .get_component_mut::<UIControlState>(control)
        .and_then(|c| c.text_field.as_mut())
        .map(leave)
    else {
        return;
    };
    settle(world, state, control, change);
}

/// Hand focus back to `control` with the selection and caret
/// [`set_aside_field`] kept, inside whatever text it holds now.
pub(crate) fn resume_field(world: &mut World, state: &mut MountedUIInstance, control: Entity) {
    let value = state.direct_text_content(world, control).unwrap_or_default();
    let Some(change) = world
        .get_component_mut::<UIControlState>(control)
        .and_then(|c| c.text_field.as_mut())
        .map(|field| field.resume(&value))
    else {
        return;
    };
    settle(world, state, control, change);
}
