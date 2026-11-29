use super::empty_domain::{created_from, schema};
use super::*;

#[test]
fn replacing_a_project_closes_graph_state_and_retains_extension_schemas() {
    crate::initialize_editor_registry();
    let (_first, mut session) = created_from(schema());
    let templates = session.graphs().graph_templates();
    assert!(!templates.is_empty());
    assert!(session.graphs().graph_snapshot().is_some());
    let second = tempfile::tempdir().unwrap();
    let root = second.path().join("second-project");
    EditorSession::create_project(&root, None).unwrap();

    session.replace_project(&root).unwrap();

    assert!(session.graphs().graph_snapshot().is_none());
    assert!(!session.graphs().has_graph_clipboard());
    assert_eq!(session.graphs().graph_templates(), templates);
    session.publish_snapshot();
    assert_eq!(session.snapshot(), session.snapshot_from_published_files());
}

#[test]
fn snapshots_rebuilt_from_published_files_project_the_current_graph_session() {
    use crate::snapshot::GraphSnapshot;
    let (_temp, mut session) = created_from(schema());
    let published = session.snapshot_handle();
    let before = published.read().version;

    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([31.0, -17.0], 1.25)
            .is_success()
    );

    let rebuilt = session.snapshot_from_published_files();
    let graph = rebuilt.graph_panel().graph_editor.as_ref().unwrap();
    assert_eq!(graph.view.pan, [31.0, -17.0]);
    assert_eq!(graph.view.zoom, 1.25);
    assert_eq!(rebuilt, session.snapshot());
    assert_eq!(published.read().version, before);
}
