use crate::presentation::inspector::FieldFeedback;
use crate::session::{EditorCommandErrorKind, EditorCommandResult};

#[test]
fn only_a_failed_edit_shows_an_error_against_its_row() {
    let mut feedback = FieldFeedback::default();
    feedback.record(
        "row",
        &EditorCommandResult::failed(
            "invalid float literal",
            "inspector",
            EditorCommandErrorKind::Validation,
            Vec::new(),
        ),
    );
    assert_eq!(
        feedback,
        FieldFeedback {
            stamp: "row".to_string(),
            message: "invalid float literal".to_string(),
        }
    );

    // The value the field already held changes nothing, which is no failure:
    // the error goes, and none takes its place.
    feedback.record(
        "row",
        &EditorCommandResult::no_op("Field already has that value.", "inspector", Vec::new()),
    );
    assert_eq!(feedback, FieldFeedback::default());

    feedback.record(
        "row",
        &EditorCommandResult::failed(
            "invalid float literal",
            "inspector",
            EditorCommandErrorKind::Validation,
            Vec::new(),
        ),
    );
    feedback.record(
        "row",
        &EditorCommandResult::succeeded("Edited.", "inspector", Vec::new()),
    );
    assert_eq!(feedback, FieldFeedback::default());
}
