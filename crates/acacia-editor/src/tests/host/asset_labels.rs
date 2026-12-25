use super::undo_operations::{asset_id, import_route, open_project, redo, succeeds, undo, write_source};
use super::*;

fn set_labels(id: &str, labels: &[&str]) -> EditorHostRequest {
    let labels = labels.iter().map(|label| EditorHostValue::from(*label)).collect();
    EditorHostRequest::new("Acacia.Editor.Session.Assets.SetLabels")
        .with_argument("id", id.into())
        .with_argument("labels", EditorHostValue::List(labels))
}

/// The labels the project's import store holds for `id`.
pub(super) fn stored_labels(project_dir: &Path, id: &str) -> Vec<String> {
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let entry = store
        .registry()
        .lookup(id.parse().unwrap())
        .expect("a registered asset");
    entry.labels().to_vec()
}

/// The labels the editor's asset row shows for `id`.
pub(super) fn row_labels(host: &EditorFixture, id: &str) -> Vec<String> {
    let snapshot = host.session.snapshot();
    let asset = snapshot.assets.iter().find(|asset| asset.id == id).unwrap();
    asset.labels.clone()
}

/// Setting labels is a journaled step: undo and redo move the project's
/// import store with the editor's rows, so an earlier step still undoes.
#[test]
fn set_labels_undo_and_redo_reach_the_import_store() {
    let (_temp, project_dir, mut host) = open_project();
    let source = write_source(&project_dir, "plant trees\n");
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    let id = asset_id(&host, "assets/notes/todo.txt").unwrap();

    succeeds(&mut host, set_labels(&id, &["urgent", "garden"]));
    assert_eq!(stored_labels(&project_dir, &id), ["garden", "urgent"]);
    assert_eq!(row_labels(&host, &id), ["garden", "urgent"]);

    undo(&mut host);
    assert!(stored_labels(&project_dir, &id).is_empty(), "undo reaches the store");
    assert!(row_labels(&host, &id).is_empty());
    redo(&mut host);
    assert_eq!(stored_labels(&project_dir, &id), ["garden", "urgent"]);
    assert_eq!(row_labels(&host, &id), ["garden", "urgent"]);

    undo(&mut host);
    undo(&mut host);
    assert!(!source.exists(), "the import before the labels still undoes");
    assert_eq!(asset_id(&host, "assets/notes/todo.txt"), None);
}

/// Setting the labels an asset already holds records no step.
#[test]
fn set_labels_an_asset_already_holds_records_no_step() {
    let (_temp, project_dir, mut host) = open_project();
    write_source(&project_dir, "plant trees\n");
    succeeds(&mut host, import_route("assets/notes/todo.txt"));
    let id = asset_id(&host, "assets/notes/todo.txt").unwrap();
    succeeds(&mut host, set_labels(&id, &["urgent"]));
    succeeds(&mut host, EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"));

    succeeds(&mut host, set_labels(&id, &[" urgent ", "urgent"]));
    assert!(!host.session.snapshot().can_undo);
    assert_eq!(stored_labels(&project_dir, &id), ["urgent"]);
}
