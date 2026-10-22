use super::*;

fn context<'a>(text: &'a str, bound: &'a str, target: &'a str) -> FieldContext<'a> {
    FieldContext {
        text,
        bound,
        target,
        focused: true,
        commit_on_blur: true,
        clear_on_accept: false,
        rejected: false,
    }
}

#[test]
fn delayed_commit_cannot_edit_a_replacement_target() {
    for event in [FieldEvent::Accept, FieldEvent::Blur] {
        let mut edit = FieldEdit::default();
        edit.transition(FieldEvent::Focus, &context("1", "1", "a"));
        assert!(
            edit.transition(FieldEvent::Edit, &context("2", "1", "a"))
                .edited
        );
        assert!(
            !edit
                .transition(FieldEvent::Change, &context("2", "9", "b"))
                .edited
        );
        let effect = edit.transition(event, &context("2", "9", "b"));
        assert!(!effect.commit);
        assert_eq!(effect.replacement.as_deref(), Some("9"));
        assert!(!edit.dirty);
    }
}

#[test]
fn accept_and_blur_commit_once_and_external_undo_is_not_reapplied() {
    let mut edit = FieldEdit::default();
    edit.transition(FieldEvent::Focus, &context("1", "1", "a"));
    edit.transition(FieldEvent::Edit, &context("2", "1", "a"));
    assert!(
        edit.transition(FieldEvent::Accept, &context("2", "1", "a"))
            .commit
    );
    let blur = edit.transition(FieldEvent::Blur, &context("2", "1", "a"));
    assert!(!blur.commit);
    assert_eq!(blur.replacement.as_deref(), Some("1"));
}

#[test]
fn edit_and_deferred_change_emit_one_preview() {
    let mut edit = FieldEdit::default();
    edit.transition(FieldEvent::Focus, &context("1", "1", "a"));
    assert!(
        edit.transition(FieldEvent::Edit, &context("2", "1", "a"))
            .edited
    );
    assert!(
        !edit
            .transition(FieldEvent::Change, &context("2", "1", "a"))
            .edited
    );
    assert!(
        edit.transition(FieldEvent::Blur, &context("2", "1", "a"))
            .commit
    );
}

#[test]
fn cancel_and_rejection_discard_dirty_text_before_native_blur() {
    for event in [FieldEvent::Cancel, FieldEvent::Rejected] {
        let mut edit = FieldEdit::default();
        edit.transition(FieldEvent::Edit, &context("invalid", "1", "a"));
        assert_eq!(
            edit.transition(event, &context("invalid", "1", "a"))
                .replacement
                .as_deref(),
            Some("1")
        );
        assert!(
            !edit
                .transition(FieldEvent::Change, &context("1", "1", "a"))
                .edited
        );
        assert!(
            !edit
                .transition(FieldEvent::Blur, &context("1", "1", "a"))
                .commit
        );
    }
}

#[test]
fn cleared_command_does_not_become_a_new_edit() {
    let mut edit = FieldEdit::default();
    let mut input = context("help", "", "command");
    input.clear_on_accept = true;
    input.commit_on_blur = false;
    edit.transition(FieldEvent::Edit, &input);
    assert!(edit.transition(FieldEvent::Accept, &input).commit);
    assert_eq!(
        edit.transition(FieldEvent::Accepted, &input)
            .replacement
            .as_deref(),
        Some("")
    );
    input.text = "";
    assert!(!edit.transition(FieldEvent::Change, &input).edited);
    assert!(!edit.transition(FieldEvent::Blur, &input).commit);
}
