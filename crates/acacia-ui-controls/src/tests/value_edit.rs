use super::*;

fn context() -> ValueContext<'static> {
    ValueContext {
        value: 0.5,
        minimum: 0.0,
        maximum: 1.0,
        target: "opacity",
    }
}

#[test]
fn scrub_previews_then_commits_once() {
    let mut edit = ValueEdit::default();
    assert_eq!(
        edit.transition(ValueEvent::Begin(0.6), &context()).moved,
        Some(0.6)
    );
    assert_eq!(
        edit.transition(ValueEvent::Move(2.0), &context()).moved,
        Some(1.0)
    );
    assert_eq!(
        edit.transition(ValueEvent::Release, &context()).commit,
        Some(1.0)
    );
    assert_eq!(
        edit.transition(ValueEvent::Release, &context()),
        ValueEffect::default()
    );
}

#[test]
fn lost_capture_reverts_live_preview_without_committing() {
    let mut edit = ValueEdit::default();
    edit.transition(ValueEvent::Begin(0.7), &context());
    let effect = edit.transition(ValueEvent::Cancel, &context());
    assert_eq!(effect.moved, Some(0.5));
    assert_eq!(effect.commit, None);
    assert!(!edit.dragging);
    assert_eq!(
        edit.transition(ValueEvent::Release, &context()).commit,
        None
    );
}

#[test]
fn switching_targets_drops_both_pointer_and_numeric_edits() {
    let mut edit = ValueEdit::default();
    let mut next = context();
    next.target = "another-node";
    edit.transition(ValueEvent::Begin(0.7), &context());
    assert_eq!(edit.transition(ValueEvent::Release, &next).commit, None);
    edit.transition(ValueEvent::OpenInput, &context());
    assert_eq!(
        edit.transition(ValueEvent::Submit("0.8"), &next).commit,
        None
    );
}

#[test]
fn inline_input_rejects_nonfinite_and_commits_only_a_changed_clamped_value() {
    for (text, expected) in [
        ("2", Some(1.0)),
        ("-1", Some(0.0)),
        ("0.5", None),
        ("NaN", None),
        ("inf", None),
        ("invalid", None),
    ] {
        let mut edit = ValueEdit::default();
        edit.transition(ValueEvent::OpenInput, &context());
        assert_eq!(
            edit.transition(ValueEvent::Submit(text), &context()).commit,
            expected
        );
        assert!(!edit.editing);
        assert_eq!(
            edit.transition(ValueEvent::Submit(text), &context()).commit,
            None
        );
    }
}
