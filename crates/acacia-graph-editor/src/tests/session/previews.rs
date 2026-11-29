use std::path::{Path, PathBuf};

use crate::session::GraphEditing;
use acacia_core::AssetId;
use acacia_editor::session::{
    EditorCommandStatus, EditorSession, PreviewDisposition, PreviewEvent, PreviewHooks,
    PreviewSubject,
};
use std::sync::{Arc, Mutex};

struct AssetProject {
    _temp: tempfile::TempDir,
    project_dir: PathBuf,
    session: EditorSession,
}

impl AssetProject {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        Self {
            _temp: temp,
            project_dir,
            session,
        }
    }

    fn open(&mut self, asset_id: AssetId, preview: FixturePreview) -> HeardLog {
        open(&mut self.session, PreviewSubject::Asset(asset_id), preview).1
    }
}

fn asset_id_at(session: &EditorSession, path: &str) -> AssetId {
    let assets = session.snapshot().assets;
    let asset = assets.iter().find(|asset| asset.path == path).unwrap();
    asset.id.parse().unwrap()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Heard {
    Event(PreviewEvent),
    TornDown(Option<PreviewEvent>),
}
type HeardLog = Arc<Mutex<Vec<Heard>>>;
#[derive(Debug, Default)]
struct FixturePreview {
    heard: HeardLog,
    keep: Vec<PreviewEvent>,
}
impl FixturePreview {
    fn keeping(keep: &[PreviewEvent]) -> Self {
        Self {
            keep: keep.to_vec(),
            ..Self::default()
        }
    }
}
impl PreviewHooks for FixturePreview {
    fn on_event(
        &mut self,
        event: PreviewEvent,
        _session: &mut EditorSession,
    ) -> PreviewDisposition {
        self.heard.lock().unwrap().push(Heard::Event(event));
        if self.keep.contains(&event) {
            PreviewDisposition::Keep
        } else {
            PreviewDisposition::TearDown
        }
    }
    fn tear_down(&mut self, cause: Option<PreviewEvent>, _session: &mut EditorSession) {
        self.heard.lock().unwrap().push(Heard::TornDown(cause));
    }
}
fn open(
    session: &mut EditorSession,
    subject: PreviewSubject,
    preview: FixturePreview,
) -> (acacia_editor::session::PreviewOwnerId, HeardLog) {
    let heard = Arc::clone(&preview.heard);
    let id = session.open_preview("test.fixture", subject, Box::new(preview));
    (id, heard)
}
fn heard(log: &HeardLog) -> Vec<Heard> {
    log.lock().unwrap().clone()
}
fn torn_down_by(event: PreviewEvent) -> Vec<Heard> {
    vec![Heard::Event(event), Heard::TornDown(Some(event))]
}
use acacia_graph::{GraphDocument, GraphId, GraphSourceDocument, descriptor};

fn graph_asset(session: &mut EditorSession, project_dir: &Path, name: &str) -> AssetId {
    let document = GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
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
        session
            .graphs_mut()
            .open_graph_asset(&asset_id.to_string())
            .status,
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

    let closed = project.session.graphs_mut().close_graph_asset();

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
    assert!(project.session.graphs().graph_snapshot().is_none());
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
