use super::*;

/// The delete dialog offers only the removals the project allows, and Cancel
/// beside them.
#[test]
fn the_delete_dialog_offers_what_the_project_allows() {
    for ((remove, trash), buttons) in [
        (
            (true, true),
            r#"YesNoCancelCustom("Remove from List", "Move to Trash", "Cancel")"#,
        ),
        (
            (true, false),
            r#"OkCancelCustom("Remove from List", "Cancel")"#,
        ),
        (
            (false, true),
            r#"OkCancelCustom("Move to Trash", "Cancel")"#,
        ),
    ] {
        let request = DeleteRequest {
            path: PathBuf::new(),
            name: String::new(),
            message: String::new(),
            remove,
            trash,
        };
        assert_eq!(format!("{:?}", delete_buttons(&request)), buttons);
    }
}

/// The delete dialog answers with the label of the button pressed, on NSAlert
/// and on zenity alike; any other answer is a dialog that failed to open or
/// closed without one, which leaves the project alone.
#[test]
fn the_delete_dialog_removes_by_the_button_pressed() {
    let removed = |response| match removal(response) {
        Some(ProjectRemoval::Unregister) => "unregister",
        Some(ProjectRemoval::Trash) => "trash",
        None => "stays",
    };
    for (response, outcome) in [
        (
            MessageDialogResult::Custom("Remove from List".into()),
            "unregister",
        ),
        (MessageDialogResult::Custom("Move to Trash".into()), "trash"),
        (MessageDialogResult::Custom("Cancel".into()), "stays"),
        (MessageDialogResult::Cancel, "stays"),
        (MessageDialogResult::Ok, "stays"),
    ] {
        assert_eq!(removed(response.clone()), outcome, "{response:?}");
    }
}
