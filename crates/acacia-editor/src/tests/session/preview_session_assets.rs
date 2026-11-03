use std::path::{Path, PathBuf};

use crate::state::AssetLifecycleState;

use super::*;

struct AssetProject {
    _temp: tempfile::TempDir,
    project_dir: PathBuf,
    session: EditorSession,
    first: AssetId,
    second: AssetId,
}

impl AssetProject {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        std::fs::create_dir_all(project_dir.join("assets/custom")).unwrap();
        let first = imported_asset(&mut session, &project_dir, "first.txt");
        let second = imported_asset(&mut session, &project_dir, "second.txt");
        Self {
            _temp: temp,
            project_dir,
            session,
            first,
            second,
        }
    }

    fn open(&mut self, asset_id: AssetId, preview: FixturePreview) -> HeardLog {
        open(&mut self.session, PreviewSubject::Asset(asset_id), preview).1
    }
}

fn imported_asset(session: &mut EditorSession, project_dir: &Path, name: &str) -> AssetId {
    let path = format!("assets/custom/{name}");
    std::fs::write(project_dir.join(&path), name).unwrap();
    assert_eq!(
        session.import_asset(&path).status,
        EditorCommandStatus::Succeeded
    );
    asset_id_at(session, &path)
}

fn asset_id_at(session: &EditorSession, path: &str) -> AssetId {
    let assets = session.snapshot().assets;
    let asset = assets.iter().find(|asset| asset.path == path).unwrap();
    asset.id.parse().unwrap()
}

#[test]
fn reimporting_an_asset_replaces_only_its_previews() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());

    let reimported = project.session.reimport_asset(&project.first.to_string());

    assert_eq!(reimported.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn importing_over_an_asset_replaces_its_previews() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());

    let imported = project
        .session
        .import_asset_with_options("assets/custom/first.txt", true);

    assert_eq!(imported.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn reimporting_stale_assets_replaces_their_previews() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());
    std::fs::write(
        project.project_dir.join("assets/custom/first.txt"),
        "edited",
    )
    .unwrap();

    let reimported = project.session.reimport_stale_assets();

    assert_eq!(reimported.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn a_background_import_replaces_the_previews_of_its_outcomes() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());
    let generation = acacia_asset::ProjectImportStore::open(&project.project_dir)
        .unwrap()
        .generation_sha256()
        .cloned()
        .unwrap();
    let outcome = acacia_import::ImportOutcome {
        asset_id: project.first,
        importer_id: "test.importer".to_string(),
        source_path: "assets/custom/first.txt".to_string(),
        executed: true,
        artifacts: Vec::new(),
    };

    let applied = project
        .session
        .apply_background_import(&[outcome], &generation);

    assert_eq!(applied.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn a_refresh_replaces_only_previews_whose_registry_row_changed() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());

    assert_eq!(
        project.session.refresh_assets().status,
        EditorCommandStatus::Succeeded
    );
    assert!(heard(&on_first).is_empty(), "nothing changed yet");

    std::fs::write(
        project.project_dir.join("assets/custom/first.txt"),
        "edited",
    )
    .unwrap();
    assert_eq!(
        project.session.refresh_assets().status,
        EditorCommandStatus::Succeeded
    );

    let assets = project.session.snapshot().assets;
    let first = project.first.to_string();
    let row = assets.iter().find(|asset| asset.id == first).unwrap();
    assert_eq!(row.lifecycle_state, AssetLifecycleState::ImportStale);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn a_kept_preview_follows_its_asset_through_rename_move_and_undo() {
    let mut project = AssetProject::new();
    let replaced = Heard::Event(PreviewEvent::AssetReplaced);
    let first = project.first.to_string();
    let on_first = project.open(
        project.first,
        FixturePreview::keeping(&[PreviewEvent::AssetReplaced]),
    );
    let on_second = project.open(project.second, Default::default());

    let renamed = project.session.rename_asset(&first, "hero.txt");
    assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), vec![replaced]);

    // Move and undo journal paths alone, so these reach the preview only if it
    // noticed where the rename put the file.
    let moved = project.session.move_asset(&first, "assets/moved/hero.txt");
    assert_eq!(moved.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), vec![replaced, replaced]);

    let undone = project.session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), vec![replaced, replaced, replaced]);

    let redone = project.session.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert_eq!(
        heard(&on_first),
        vec![replaced, replaced, replaced, replaced]
    );

    assert!(heard(&on_second).is_empty());
}

#[test]
fn deleting_an_asset_replaces_its_previews() {
    let mut project = AssetProject::new();
    let on_first = project.open(project.first, Default::default());
    let on_second = project.open(project.second, Default::default());

    let deleted = project.session.delete_asset(&project.first.to_string());

    assert_eq!(deleted.status, EditorCommandStatus::Succeeded);
    assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::AssetReplaced));
    assert!(heard(&on_second).is_empty());
}

#[test]
fn a_preview_does_not_hear_events_after_the_one_that_ended_it() {
    let mut project = AssetProject::new();
    let log = project.open(project.first, Default::default());

    project.session.delete_asset(&project.first.to_string());
    project.session.refresh_assets();
    project.session.undo();

    assert_eq!(heard(&log), torn_down_by(PreviewEvent::AssetReplaced));
}

#[cfg(feature = "editor-package-acacia-graph")]
mod graph_documents {
    use acacia_graph::{GraphDocument, GraphId, GraphSourceDocument, descriptor};

    use super::*;

    fn graph_asset(session: &mut EditorSession, project_dir: &Path, name: &str) -> AssetId {
        let document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        let source = GraphSourceDocument::from_graph(document).unwrap();
        let path = format!("assets/graphs/{name}.acaciadata");
        let file = project_dir.join(&path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, source.source_bytes()).unwrap();
        assert_eq!(
            session.refresh_assets().status,
            EditorCommandStatus::Succeeded
        );
        asset_id_at(session, &path)
    }

    fn open_graph(session: &mut EditorSession, asset_id: AssetId) {
        assert_eq!(
            session.open_graph_asset(&asset_id.to_string()).status,
            EditorCommandStatus::Succeeded
        );
    }

    #[test]
    fn closing_a_graph_tears_down_the_previews_of_that_document() {
        let mut project = AssetProject::new();
        let project_dir = project.project_dir.clone();
        let graph = graph_asset(&mut project.session, &project_dir, "open");
        let other = graph_asset(&mut project.session, &project_dir, "other");
        open_graph(&mut project.session, graph);
        let on_graph = project.open(graph, Default::default());
        let on_other = project.open(other, Default::default());

        let closed = project.session.close_graph_asset();

        assert_eq!(closed.status, EditorCommandStatus::Succeeded);
        assert_eq!(heard(&on_graph), torn_down_by(PreviewEvent::DocumentClosed));
        assert!(heard(&on_other).is_empty());
    }

    #[test]
    fn opening_another_graph_closes_the_previous_document_but_reopening_does_not() {
        let mut project = AssetProject::new();
        let project_dir = project.project_dir.clone();
        let first = graph_asset(&mut project.session, &project_dir, "first");
        let second = graph_asset(&mut project.session, &project_dir, "second");
        open_graph(&mut project.session, first);
        let on_first = project.open(first, Default::default());

        open_graph(&mut project.session, first);
        assert!(heard(&on_first).is_empty());

        open_graph(&mut project.session, second);
        assert_eq!(heard(&on_first), torn_down_by(PreviewEvent::DocumentClosed));
    }

    #[test]
    fn deleting_an_open_graph_overlaps_two_events_and_tears_down_once() {
        let mut project = AssetProject::new();
        let project_dir = project.project_dir.clone();
        let graph = graph_asset(&mut project.session, &project_dir, "open");
        open_graph(&mut project.session, graph);
        let ended_by_first = project.open(graph, Default::default());
        let ended_by_second = project.open(
            graph,
            FixturePreview::keeping(&[PreviewEvent::AssetReplaced]),
        );

        // One command: the journal says the asset was replaced, then the Graph
        // session notices its source is gone and closes the document.
        let deleted = project.session.delete_asset(&graph.to_string());

        assert_eq!(deleted.status, EditorCommandStatus::Succeeded);
        assert!(project.session.graph_snapshot().is_none());
        assert_eq!(
            heard(&ended_by_first),
            torn_down_by(PreviewEvent::AssetReplaced)
        );
        assert_eq!(
            heard(&ended_by_second),
            vec![
                Heard::Event(PreviewEvent::AssetReplaced),
                Heard::Event(PreviewEvent::DocumentClosed),
                Heard::TornDown(Some(PreviewEvent::DocumentClosed)),
            ]
        );
    }
}
