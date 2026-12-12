use std::path::PathBuf;

use acacia_editor::session::EditorCommandResult;

use super::*;

fn sample_save_state() -> SaveState {
    SaveState {
        root: PathBuf::from("/tmp/reviewed-editor-save"),
        setup: Vec::new(),
        initial: Ok(initial_projection()),
        initial_bytes: Ok(b"initial".to_vec()),
        rename: EditorCommandResult::succeeded("renamed", "inspector", WORLD_EDIT_HINTS.to_vec()),
        renamed: Ok(renamed_projection("Main Camera")),
        result: Some(SaveResult {
            save: EditorCommandResult::succeeded(
                "saved",
                "project",
                vec![EditorRefreshHint::World, EditorRefreshHint::Console],
            ),
            saved: Ok(saved_projection()),
            saved_bytes: Ok(expected_saved_world().as_bytes().to_vec()),
            reopen_error: None,
            reopened_root: Ok(()),
            reopened: Ok(reopened_saved_projection()),
            reopened_bytes: Ok(expected_saved_world().as_bytes().to_vec()),
        }),
    }
}

#[test]
fn qualify_saved_bytes_rejects_unchanged_initial_and_mismatched_saved_bytes() {
    let mut valid = sample_save_state();
    valid.qualify_saved_bytes().unwrap();

    valid.initial_bytes = Ok(expected_saved_world().as_bytes().to_vec());
    assert!(valid.qualify_saved_bytes().unwrap_err().contains("already equals"));

    let mut wrong_saved = sample_save_state();
    wrong_saved.result.as_mut().unwrap().saved_bytes = Ok(b"stale bytes".to_vec());
    assert!(
        wrong_saved
            .qualify_saved_bytes()
            .unwrap_err()
            .contains("saved world digest")
    );

    let mut wrong_reopen = sample_save_state();
    wrong_reopen.result.as_mut().unwrap().reopened_bytes = Ok(b"reopen drift".to_vec());
    assert!(
        wrong_reopen
            .qualify_saved_bytes()
            .unwrap_err()
            .contains("reopen changed")
    );
}
