use super::undo_operations::{
    EXECUTE, asset_id, import_route, open_project, operation, redo, succeeds, undo, write_source,
};
use super::*;

fn move_route(id: &str, folder: &str) -> EditorHostRequest {
    EditorHostRequest::new("Acacia.Editor.Session.Assets.Move")
        .with_argument("id", id.into())
        .with_argument("targetFolder", folder.into())
}

/// A project with `assets/notes/todo.txt` imported, and that asset's id.
fn project_with_notes() -> (tempfile::TempDir, std::path::PathBuf, EditorFixture, String) {
    let (temp, project_dir, mut host) = open_project();
    write_source(&project_dir, "plant trees\n");
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    let id = asset_id(&host, "assets/notes/todo.txt").expect("the source is an asset");
    (temp, project_dir, host, id)
}

/// The Move route takes the folder an asset goes into, spelled as the
/// folder routes take theirs, and the asset keeps its file name there.
#[test]
fn move_takes_the_target_folder_and_keeps_the_file_name() {
    let (_temp, project_dir, mut host, id) = project_with_notes();

    succeeds(&mut host, move_route(&id, "archive/old"));
    assert_eq!(asset_id(&host, "assets/archive/old/todo.txt"), Some(id.clone()));
    let moved = project_dir.join("assets/archive/old/todo.txt");
    assert_eq!(std::fs::read_to_string(moved).unwrap(), "plant trees\n");
    assert!(!project_dir.join("assets/notes/todo.txt").exists());

    succeeds(&mut host, move_route(&id, "/assets/notes/"));
    assert_eq!(asset_id(&host, "assets/notes/todo.txt"), Some(id.clone()));

    succeeds(&mut host, move_route(&id, ""));
    assert_eq!(asset_id(&host, "assets/todo.txt"), Some(id));
    assert!(project_dir.join("assets/todo.txt").is_file());
}

/// Moving an asset no registry row names is refused as a missing asset,
/// and adds no undo step.
#[test]
fn move_refuses_an_asset_the_registry_does_not_hold() {
    let (_temp, _project_dir, mut host, _id) = project_with_notes();
    succeeds(&mut host, EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));
    let unknown = uuid::Uuid::new_v4().to_string();
    let response = host.dispatch(move_route(&unknown, "archive"));
    let error = response.error.expect("refused");
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert!(error.message.contains(&unknown), "{error:?}");
    assert!(!host.session.snapshot().can_undo);
}

/// Executing a MoveAsset operation moves the asset into its new folder as
/// one step under the operation's label, which undoes and redoes.
#[test]
fn execute_move_asset_moves_into_the_new_folder() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let moved = serde_json::json!({
        "kind": "MoveAsset", "label": "File notes", "asset": id,
        "previousFolder": "notes", "newFolder": "archive"
    });
    succeeds(&mut host, operation(EXECUTE, moved));
    assert_eq!(asset_id(&host, "assets/archive/todo.txt"), Some(id.clone()));
    assert!(project_dir.join("assets/archive/todo.txt").is_file());
    assert_eq!(host.session.snapshot().undo_label, "File notes");

    undo(&mut host);
    assert_eq!(asset_id(&host, "assets/notes/todo.txt"), Some(id.clone()));
    assert!(project_dir.join("assets/notes/todo.txt").is_file());
    assert!(!project_dir.join("assets/archive/todo.txt").exists());
    redo(&mut host);
    assert_eq!(asset_id(&host, "assets/archive/todo.txt"), Some(id));
    assert!(!project_dir.join("assets/notes/todo.txt").exists());
}
