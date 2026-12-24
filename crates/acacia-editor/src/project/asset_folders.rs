//! Asset folders made and deleted as undo steps. A folder has no registry
//! row, so its step leaves the import generation as it is and journals the
//! folder as a move through the editor trash: undo moves a made folder into
//! the trash and a deleted one back out of it, and redo the other way.

use std::path::Path;

use crate::state::EditorState;

use super::paths::{apply_asset_file_moves, editor_folder_trash_dir, open_project_dir_from_state};
use super::{AssetFileMove, AssetFilesystemOperation, EditorProjectError, begin_journaled_asset_write};

/// Make `folder`, under the open project's `assets/`, and every folder above
/// it that is missing, as one undo step labelled `label`. Undo moves the
/// topmost folder it made into the editor trash. A folder that is already
/// there is left alone, and the step does nothing.
pub(crate) fn create_asset_folder_journaled(
    state: &mut EditorState,
    folder: &Path,
    label: String,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let mut operation = unchanged_operation(state, label)?;
    let Some(topmost) = folder.ancestors().take_while(|path| !path.exists()).last() else {
        return Ok(operation);
    };
    let topmost = topmost.to_path_buf();
    std::fs::create_dir_all(folder)?;
    let trash = editor_folder_trash_dir(&operation.project_dir, operation.transaction_id, &topmost);
    operation.moves.push(AssetFileMove {
        from: trash,
        to: topmost,
    });
    record(state, &operation);
    Ok(operation)
}

/// Delete `folder`, an empty folder under the open project's `assets/`, as
/// one undo step labelled `label`: it moves into the editor trash, and undo
/// moves it back.
pub(crate) fn delete_asset_folder_journaled(
    state: &mut EditorState,
    folder: &Path,
    label: String,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if std::fs::read_dir(folder)?.next().is_some() {
        return Err(folder_error(
            std::io::ErrorKind::DirectoryNotEmpty,
            folder,
            "is not empty",
        ));
    }
    let mut operation = unchanged_operation(state, label)?;
    let file_move = AssetFileMove {
        from: folder.to_path_buf(),
        to: editor_folder_trash_dir(&operation.project_dir, operation.transaction_id, folder),
    };
    apply_asset_file_moves([file_move.clone()])?;
    operation.moves.push(file_move);
    record(state, &operation);
    Ok(operation)
}

/// Record `folder`, which other code already made (`made`) or deleted, as
/// one undo step labelled `label`. Undo deletes it, or makes it again,
/// through the editor trash, as for a step the editor did itself.
pub(crate) fn record_asset_folder_journaled(
    state: &mut EditorState,
    folder: &Path,
    made: bool,
    label: String,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let mut operation = unchanged_operation(state, label)?;
    let trash = editor_folder_trash_dir(&operation.project_dir, operation.transaction_id, folder);
    let file_move = if made {
        if !folder.is_dir() {
            return Err(folder_error(std::io::ErrorKind::NotFound, folder, "is not there"));
        }
        AssetFileMove {
            from: trash,
            to: folder.to_path_buf(),
        }
    } else {
        if folder.exists() {
            return Err(folder_error(
                std::io::ErrorKind::AlreadyExists,
                folder,
                "is still there",
            ));
        }
        std::fs::create_dir_all(&trash)?;
        AssetFileMove {
            from: folder.to_path_buf(),
            to: trash,
        }
    };
    operation.moves.push(file_move);
    record(state, &operation);
    Ok(operation)
}

fn folder_error(kind: std::io::ErrorKind, folder: &Path, what: &str) -> EditorProjectError {
    EditorProjectError::IO(std::io::Error::new(
        kind,
        format!("asset folder {} {what}", folder.display()),
    ))
}

/// An operation labelled `label` that leaves the project on the import
/// generation it is on.
fn unchanged_operation(state: &EditorState, label: String) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (_write, generation) = begin_journaled_asset_write(&project_dir)?;
    Ok(AssetFilesystemOperation::unchanged(label, project_dir, generation))
}

/// Record the undo step of `operation`, which leaves every asset row as it is.
fn record(state: &mut EditorState, operation: &AssetFilesystemOperation) {
    let assets = state.assets().to_vec();
    state.record_asset_filesystem_edit_in_transaction(operation.transaction_id, operation.label.clone(), assets);
}
