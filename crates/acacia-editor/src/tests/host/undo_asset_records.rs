use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use super::asset_labels::{row_labels, stored_labels};
use super::undo_operations::{
    RECORD, asset_id, import_route, open_project, operation, redo, succeeds, undo, write_source,
};
use super::*;

const NOTES: &str = "assets/notes/todo.txt";
const VALIDATION: EditorHostErrorKind = EditorHostErrorKind::Validation;

/// A project with `assets/notes/todo.txt` imported and an empty history,
/// and that asset's id.
fn project_with_notes() -> (tempfile::TempDir, std::path::PathBuf, EditorFixture, String) {
    let (temp, project_dir, mut host) = open_project();
    write_source(&project_dir, "plant trees\n");
    succeeds(&mut host, import_route(NOTES));
    let id = asset_id(&host, NOTES).expect("the source is an asset");
    clear_history(&mut host);
    (temp, project_dir, host, id)
}

fn clear_history(host: &mut EditorFixture) {
    succeeds(host, EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));
}

/// Record `operation`, which must be refused as `kind` with `reason` in
/// its message and leave no undo step.
fn refused(host: &mut EditorFixture, value: serde_json::Value, kind: EditorHostErrorKind, reason: &str) {
    let response = host.dispatch(operation(RECORD, value));
    let error = response.error.expect("refused");
    assert_eq!(error.kind, kind, "{error:?}");
    assert!(error.message.contains(reason), "{error:?}");
    assert!(!host.session.snapshot().can_undo, "a refused record leaves no step");
}

fn rename(id: &str, previous: &str, new: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "RenameAsset", "label": "Finish notes", "asset": id, "previousName": previous, "newName": new
    })
}

fn move_to(id: &str, previous: &str, new: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "MoveAsset", "label": "File notes", "asset": id, "previousFolder": previous, "newFolder": new
    })
}

fn delete(id: &str, bytes: Option<&[u8]>) -> serde_json::Value {
    serde_json::json!({
        "kind": "DeleteAsset", "label": "Drop notes", "asset": id, "path": NOTES,
        "previousBytes": bytes.map(|bytes| BASE64.encode(bytes))
    })
}

fn labels(id: &str, previous: &[&str], new: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "kind": "SetAssetLabels", "label": "Tag notes", "asset": id, "previousLabels": previous, "newLabels": new
    })
}

/// Whether the project's import store holds the asset `id`.
fn in_registry(project_dir: &Path, id: &str) -> bool {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    store.registry().lookup(id.parse().unwrap()).is_some()
}

/// Where the editor trash keeps the source of the notes asset `id`.
fn trashed_notes(project_dir: &Path, id: &str) -> std::path::PathBuf {
    acacia_paths::project_cache_dir(project_dir)
        .join("editor-trash")
        .join(format!("{id}-todo.txt"))
}

/// Recording a rename the caller already made on disk brings the registry
/// to it as one step: undo names the file as before, and redo as renamed.
#[test]
fn record_rename_asset_follows_a_file_already_renamed() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let old = project_dir.join(NOTES);
    let new = project_dir.join("assets/notes/done.txt");
    std::fs::rename(&old, &new).unwrap();

    succeeds(&mut host, operation(RECORD, rename(&id, "todo.txt", "done.txt")));
    assert_eq!(asset_id(&host, "assets/notes/done.txt"), Some(id.clone()));
    assert_eq!(asset_id(&host, NOTES), None);
    assert_eq!(host.session.snapshot().undo_label, "Finish notes");
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "plant trees\n");

    undo(&mut host);
    assert_eq!(asset_id(&host, NOTES), Some(id.clone()));
    assert_eq!(std::fs::read_to_string(&old).unwrap(), "plant trees\n");
    assert!(!new.exists());
    redo(&mut host);
    assert_eq!(asset_id(&host, "assets/notes/done.txt"), Some(id));
    assert!(new.is_file() && !old.exists());
}

/// The names under which the notes folder lists the notes file, in any
/// case.
fn listed_notes(project_dir: &Path) -> Vec<String> {
    std::fs::read_dir(project_dir.join("assets/notes"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|listed| listed.eq_ignore_ascii_case("todo.txt"))
        .collect()
}

/// Recording a rename that changed only the case of the name follows the
/// file, which a file system that folds case finds under both names: undo
/// names it as before, and redo as renamed.
#[test]
fn record_rename_asset_follows_a_file_renamed_only_in_case() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    std::fs::rename(project_dir.join(NOTES), project_dir.join("assets/notes/Todo.txt")).unwrap();

    succeeds(&mut host, operation(RECORD, rename(&id, "todo.txt", "Todo.txt")));
    assert_eq!(asset_id(&host, "assets/notes/Todo.txt"), Some(id.clone()));
    assert_eq!(asset_id(&host, NOTES), None);
    assert_eq!(listed_notes(&project_dir), ["Todo.txt"]);

    undo(&mut host);
    assert_eq!(asset_id(&host, NOTES), Some(id.clone()));
    assert_eq!(listed_notes(&project_dir), ["todo.txt"]);
    redo(&mut host);
    assert_eq!(asset_id(&host, "assets/notes/Todo.txt"), Some(id));
    assert_eq!(listed_notes(&project_dir), ["Todo.txt"]);
}

/// A rename in case only that the disk does not hold is refused as any
/// other: the folder lists the file under its previous name alone.
#[test]
fn record_refuses_a_case_only_rename_the_disk_does_not_hold() {
    let (_temp, project_dir, mut host, id) = project_with_notes();

    refused(
        &mut host,
        rename(&id, "todo.txt", "Todo.txt"),
        VALIDATION,
        "no file is at 'assets/notes/Todo.txt'",
    );
    assert_eq!(asset_id(&host, NOTES), Some(id));
    assert_eq!(listed_notes(&project_dir), ["todo.txt"]);
}

/// Recording a move the caller already made on disk brings the registry to
/// it as one step, with the folders spelled as the folder routes take them.
#[test]
fn record_move_asset_follows_a_file_already_moved() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let old = project_dir.join(NOTES);
    let new = project_dir.join("assets/archive/old/todo.txt");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::rename(&old, &new).unwrap();

    succeeds(&mut host, operation(RECORD, move_to(&id, "notes", "archive/old")));
    assert_eq!(asset_id(&host, "assets/archive/old/todo.txt"), Some(id.clone()));
    assert_eq!(host.session.snapshot().undo_label, "File notes");

    undo(&mut host);
    assert_eq!(asset_id(&host, NOTES), Some(id.clone()));
    assert!(old.is_file() && !new.exists());
    redo(&mut host);
    assert_eq!(asset_id(&host, "assets/archive/old/todo.txt"), Some(id));
    assert!(new.is_file() && !old.exists());
}

/// A rename or move is recorded only when the disk holds it and the
/// registry does not: each other case is refused with what is wrong, and
/// the registry stays as it was.
#[test]
fn record_refuses_a_rename_or_move_the_disk_does_not_hold() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let old = project_dir.join(NOTES);

    refused(
        &mut host,
        rename(&id, "todo.txt", "done.txt"),
        VALIDATION,
        "no file is at 'assets/notes/done.txt'",
    );
    refused(
        &mut host,
        move_to(&id, "notes", "archive"),
        VALIDATION,
        "no file is at 'assets/archive/todo.txt'",
    );
    refused(
        &mut host,
        rename(&id, "other.txt", "done.txt"),
        VALIDATION,
        "is registered at 'assets/notes/todo.txt', not at 'assets/notes/other.txt'",
    );
    refused(
        &mut host,
        move_to(&id, "elsewhere", "archive"),
        VALIDATION,
        "is registered at 'assets/notes/todo.txt', not at 'assets/elsewhere/todo.txt'",
    );

    std::fs::copy(&old, project_dir.join("assets/notes/done.txt")).unwrap();
    refused(
        &mut host,
        rename(&id, "todo.txt", "done.txt"),
        VALIDATION,
        "a file is still at 'assets/notes/todo.txt'",
    );
    assert_eq!(asset_id(&host, NOTES), Some(id.clone()));

    let unknown = uuid::Uuid::new_v4().to_string();
    refused(
        &mut host,
        rename(&unknown, "todo.txt", "done.txt"),
        EditorHostErrorKind::Asset,
        &unknown,
    );
    let incomplete = serde_json::json!({ "kind": "RenameAsset", "label": "Finish notes", "asset": id });
    refused(
        &mut host,
        incomplete,
        EditorHostErrorKind::InvalidArguments,
        "requires 'previousName'",
    );
}

/// An edit the registry already shows was made by the editor, which
/// journaled it: recording it again is refused.
#[test]
fn record_refuses_a_rename_the_registry_already_shows() {
    let (_temp, _project_dir, mut host, id) = project_with_notes();
    succeeds(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Rename")
            .with_argument("id", id.as_str().into())
            .with_argument("newName", "done.txt".into()),
    );
    clear_history(&mut host);

    refused(
        &mut host,
        rename(&id, "todo.txt", "done.txt"),
        VALIDATION,
        "is registered at 'assets/notes/done.txt', not at 'assets/notes/todo.txt'",
    );
}

/// Recording a delete the caller already made keeps the bytes it gives:
/// undo puts the file back with them and its asset back in the registry,
/// and redo takes both away again.
#[test]
fn record_delete_asset_puts_the_given_bytes_back_on_undo() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let source = project_dir.join(NOTES);
    std::fs::remove_file(&source).unwrap();

    succeeds(&mut host, operation(RECORD, delete(&id, Some(b"plant trees\n"))));
    assert_eq!(asset_id(&host, NOTES), None);
    assert!(!source.exists());
    assert_eq!(host.session.snapshot().undo_label, "Drop notes");

    undo(&mut host);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "plant trees\n");
    assert_eq!(asset_id(&host, NOTES), Some(id));
    redo(&mut host);
    assert!(!source.exists());
    assert_eq!(asset_id(&host, NOTES), None);
}

/// A delete is recorded only with the bytes of the source the editor
/// imported, once the file is gone: anything else is refused and the asset
/// stays registered.
#[test]
fn record_delete_asset_refuses_bytes_the_editor_did_not_import() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let source = project_dir.join(NOTES);

    refused(
        &mut host,
        delete(&id, Some(b"plant trees\n")),
        VALIDATION,
        "a file is still at 'assets/notes/todo.txt'",
    );
    std::fs::remove_file(&source).unwrap();
    refused(
        &mut host,
        delete(&id, Some(b"water trees\n")),
        VALIDATION,
        "are not the source the editor imported",
    );
    refused(
        &mut host,
        delete(&id, None),
        EditorHostErrorKind::InvalidArguments,
        "requires 'previousBytes'",
    );
    let mut not_base64 = delete(&id, None);
    not_base64["previousBytes"] = "not base64!".into();
    refused(
        &mut host,
        not_base64,
        EditorHostErrorKind::InvalidArguments,
        "'previousBytes' that is not base64",
    );
    let mut elsewhere = delete(&id, Some(b"plant trees\n"));
    elsewhere["path"] = "assets/notes/other.txt".into();
    refused(
        &mut host,
        elsewhere,
        VALIDATION,
        "is registered at 'assets/notes/todo.txt', not at 'assets/notes/other.txt'",
    );
    assert_eq!(asset_id(&host, NOTES), Some(id));
    assert!(!source.exists(), "a refused record writes no file");
}

/// An asset the editor registered and never imported has no imported
/// source to hold the bytes against: its delete is refused with any bytes,
/// and the asset stays registered.
#[test]
fn record_delete_asset_refuses_an_asset_the_editor_never_imported() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    assert!(host.session.register_asset(NOTES).is_success());
    let id = asset_id(&host, NOTES).expect("the source is an asset");
    let snapshot = host.session.snapshot();
    let row = snapshot.assets.iter().find(|asset| asset.id == id).unwrap();
    assert_eq!(row.lifecycle_state, crate::state::AssetLifecycleState::Registered);
    std::fs::remove_file(&source).unwrap();

    refused(
        &mut host,
        delete(&id, Some(b"plant trees\n")),
        VALIDATION,
        "are not the source the editor imported",
    );
    assert!(in_registry(&project_dir, &id));
    assert!(
        !trashed_notes(&project_dir, &id).exists(),
        "a refused record keeps no bytes"
    );
}

/// A recorded delete the registry took is a step while another source can't
/// be read, here a link that leaves the project: the editor trash holds the
/// bytes, and undo puts the file back with them.
#[cfg(unix)]
#[test]
fn record_delete_asset_is_a_step_while_another_asset_cannot_be_read() {
    let (temp, project_dir, mut host, id) = project_with_notes();
    let later = project_dir.join("assets/notes/later.txt");
    std::fs::write(&later, "water trees\n").unwrap();
    succeeds(&mut host, import_route("assets/notes/later.txt"));
    let outside = temp.path().join("outside.txt");
    std::fs::rename(&later, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &later).unwrap();
    let source = project_dir.join(NOTES);
    std::fs::remove_file(&source).unwrap();

    succeeds(&mut host, operation(RECORD, delete(&id, Some(b"plant trees\n"))));
    assert_eq!(host.session.snapshot().undo_label, "Drop notes");
    assert!(!in_registry(&project_dir, &id), "the registry took the delete");
    assert_eq!(
        std::fs::read(trashed_notes(&project_dir, &id)).unwrap(),
        b"plant trees\n"
    );

    std::fs::remove_file(&later).unwrap();
    std::fs::rename(&outside, &later).unwrap();
    undo(&mut host);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "plant trees\n");
    assert_eq!(asset_id(&host, NOTES), Some(id));
}

/// A recorded delete the import store refuses to publish keeps the asset
/// registered and leaves no bytes in the editor trash. A generation is named
/// by what it holds, so the same delete finds the one its first record left,
/// which is damaged here.
#[test]
fn record_delete_asset_keeps_no_bytes_when_the_registry_refuses_the_delete() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let source = project_dir.join(NOTES);
    std::fs::remove_file(&source).unwrap();
    succeeds(&mut host, operation(RECORD, delete(&id, Some(b"plant trees\n"))));
    let deleted = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let generation = deleted.generation_sha256().expect("the delete was published").clone();
    undo(&mut host);
    clear_history(&mut host);
    let registry = deleted
        .root()
        .join("generations")
        .join(generation.as_str())
        .join("registry.toml");
    assert!(registry.is_file(), "undo keeps the generation for redo");
    std::fs::write(registry, "").unwrap();
    std::fs::remove_file(&source).unwrap();

    let response = host.dispatch(operation(RECORD, delete(&id, Some(b"plant trees\n"))));

    assert!(response.error.is_some(), "the store refuses the damaged generation");
    assert!(!host.session.snapshot().can_undo, "a refused record leaves no step");
    assert!(in_registry(&project_dir, &id));
    assert!(
        !trashed_notes(&project_dir, &id).exists(),
        "a refused record keeps no bytes"
    );
}

/// Recording labels writes them to the project's import store as one step
/// under the operation's label, which undoes and redoes there.
#[test]
fn record_set_asset_labels_writes_the_labels_as_one_step() {
    let (_temp, project_dir, mut host, id) = project_with_notes();

    succeeds(&mut host, operation(RECORD, labels(&id, &[], &["urgent", "garden"])));
    assert_eq!(stored_labels(&project_dir, &id), ["garden", "urgent"]);
    assert_eq!(row_labels(&host, &id), ["garden", "urgent"]);
    assert_eq!(host.session.snapshot().undo_label, "Tag notes");

    undo(&mut host);
    assert!(stored_labels(&project_dir, &id).is_empty());
    assert!(row_labels(&host, &id).is_empty());
    redo(&mut host);
    assert_eq!(stored_labels(&project_dir, &id), ["garden", "urgent"]);
}

/// Labels are recorded from the labels the registry holds: other previous
/// labels, and labels the registry already shows, are refused.
#[test]
fn record_set_asset_labels_refuses_previous_labels_the_registry_does_not_hold() {
    let (_temp, project_dir, mut host, id) = project_with_notes();

    refused(
        &mut host,
        labels(&id, &["draft"], &["urgent"]),
        VALIDATION,
        "does not hold the previous labels",
    );
    assert!(stored_labels(&project_dir, &id).is_empty());

    succeeds(&mut host, operation(RECORD, labels(&id, &[], &["urgent"])));
    clear_history(&mut host);
    refused(
        &mut host,
        labels(&id, &[], &["urgent"]),
        VALIDATION,
        "does not hold the previous labels",
    );
    assert_eq!(stored_labels(&project_dir, &id), ["urgent"]);
}

/// Recording an import of a source the caller already put in the project
/// imports it as one step: undo takes the source to the editor trash and
/// its asset out of the registry, and redo brings both back.
#[test]
fn record_import_asset_imports_a_source_already_in_the_project() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    let import = serde_json::json!({
        "kind": "ImportAsset", "label": "Import notes", "sourcePath": NOTES, "options": { "force": false }
    });

    succeeds(&mut host, operation(RECORD, import.clone()));
    let imported = asset_id(&host, NOTES).expect("the source is an asset");
    assert_eq!(host.session.snapshot().undo_label, "Import notes");

    undo(&mut host);
    assert!(!source.exists());
    assert_eq!(asset_id(&host, NOTES), None);
    redo(&mut host);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), "plant trees\n");
    assert_eq!(asset_id(&host, NOTES), Some(imported));

    clear_history(&mut host);
    refused(
        &mut host,
        import,
        VALIDATION,
        "'assets/notes/todo.txt' is already imported",
    );
}

/// Recording a reimport of a source the caller already changed imports it
/// again as one step: undo puts back the import the asset had, and redo
/// the new one. An asset whose import is of its source as it is has no
/// edit to record.
#[test]
fn record_reimport_asset_imports_a_source_already_changed() {
    let (_temp, project_dir, mut host, id) = project_with_notes();
    let import_of = |host: &EditorFixture| {
        let snapshot = host.session.snapshot();
        let asset = snapshot.assets.iter().find(|asset| asset.id == id).unwrap();
        asset.import_action_sha256.clone()
    };
    let reimport = serde_json::json!({ "kind": "ReimportAsset", "label": "Reimport notes", "asset": id });

    refused(&mut host, reimport.clone(), VALIDATION, "is not out of date");
    let first = import_of(&host);
    std::fs::write(project_dir.join(NOTES), "plant trees, then water them\n").unwrap();

    succeeds(&mut host, operation(RECORD, reimport));
    let second = import_of(&host);
    assert_ne!(second, first);
    assert_eq!(host.session.snapshot().undo_label, "Reimport notes");
    undo(&mut host);
    assert_eq!(import_of(&host), first);
    redo(&mut host);
    assert_eq!(import_of(&host), second);
}

/// Recording a reimport of an asset the project does not hold says so,
/// rather than that its import is current.
#[test]
fn record_reimport_asset_refuses_an_asset_the_project_does_not_hold() {
    let (_temp, _project_dir, mut host, _id) = project_with_notes();
    let missing = "0123456789abcdef0123456789abcdef";
    refused(
        &mut host,
        serde_json::json!({ "kind": "ReimportAsset", "label": "Reimport notes", "asset": missing }),
        EditorHostErrorKind::Asset,
        &format!("asset id '{missing}' was not found"),
    );
}

/// A kind that is no operation kind is refused by name.
#[test]
fn record_refuses_a_kind_that_is_no_operation() {
    let (_temp, _project_dir, mut host, _id) = project_with_notes();
    refused(
        &mut host,
        serde_json::json!({ "kind": "PaintAsset", "label": "Paint" }),
        EditorHostErrorKind::InvalidArguments,
        "kind 'PaintAsset' is unknown",
    );
}
