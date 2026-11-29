use super::*;
use crate::session::GraphEditing;

/// Three unconnected test-domain nodes, exposing their element ids in the
/// order they were authored, for set-selection coverage.
fn graph_multi_node_fixture() -> (tempfile::TempDir, EditorSession, Vec<GraphElementId>) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source_file = project_dir.join("assets/graphs/multi.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let make_node = |position: [f32; 2]| GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let node_a = make_node([0.0, 0.0]);
    let node_b = make_node([200.0, 0.0]);
    let node_c = make_node([400.0, 0.0]);
    let ids = vec![
        GraphElementId::Node(node_a.id),
        GraphElementId::Node(node_b.id),
        GraphElementId::Node(node_c.id),
    ];
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes = vec![node_a, node_b, node_c];

    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    let refreshed = service.refresh_assets();
    assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/multi.acaciadata")
        .unwrap()
        .id
        .clone();
    assert_eq!(
        service.select_asset(&asset_id).status,
        EditorCommandStatus::Succeeded
    );
    (temp, service, ids)
}

#[test]
fn select_graph_elements_replaces_unions_and_tracks_primary() {
    use std::collections::BTreeSet;

    let (_temp, mut service, ids) = graph_multi_node_fixture();
    let selection =
        |service: &EditorSession| service.graphs().graph_snapshot().unwrap().view.selection;
    let primary = |service: &EditorSession| service.graphs().graph_snapshot().unwrap().view.primary;

    // A non-additive replace sets the selection exactly and recomputes the
    // primary to the greatest new element -- even when a different element was
    // previously primary (mirrors the single-select `next_back` fallback).
    assert_eq!(
        service
            .graphs_mut()
            .select_graph_elements(vec![ids[0]], false)
            .status,
        EditorCommandStatus::Succeeded
    );
    let replace = service
        .graphs_mut()
        .select_graph_elements(vec![ids[1], ids[2]], false);
    assert_eq!(replace.status, EditorCommandStatus::Succeeded);
    assert_eq!(
        selection(&service),
        [ids[1], ids[2]].into_iter().collect::<BTreeSet<_>>()
    );
    assert_eq!(primary(&service), [ids[1], ids[2]].into_iter().max());

    // Additive union brings elements in without toggling and keeps a surviving
    // primary. Start from a single-element selection so its primary is known.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[1]], false);
    let union = service
        .graphs_mut()
        .select_graph_elements(vec![ids[0], ids[2]], true);
    assert_eq!(union.status, EditorCommandStatus::Succeeded);
    assert_eq!(
        selection(&service),
        ids.iter().copied().collect::<BTreeSet<_>>()
    );
    assert_eq!(primary(&service), Some(ids[1]));

    // Unlike the single-select additive path (which toggles), re-covering an
    // already-selected element with a union leaves it selected.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[1]], true);
    assert!(selection(&service).contains(&ids[1]));

    // An empty additive union is a no-op: selection and primary are unchanged.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[0]], false);
    service.graphs_mut().select_graph_elements(Vec::new(), true);
    assert_eq!(
        selection(&service),
        [ids[0]].into_iter().collect::<BTreeSet<_>>()
    );
    assert_eq!(primary(&service), Some(ids[0]));

    // An empty non-additive replace clears the selection and the primary.
    service
        .graphs_mut()
        .select_graph_elements(ids.clone(), false);
    let clear = service
        .graphs_mut()
        .select_graph_elements(Vec::new(), false);
    assert_eq!(clear.status, EditorCommandStatus::Succeeded);
    assert!(selection(&service).is_empty());
    assert_eq!(primary(&service), None);

    // A set containing an unknown element is rejected whole, exactly as the
    // single-element select rejects one bad id.
    let bogus = GraphElementId::Node(NodeId::new());
    let rejected = service
        .graphs_mut()
        .select_graph_elements(vec![ids[0], bogus], false);
    assert_eq!(rejected.status, EditorCommandStatus::Failed);
}

#[test]
fn copy_stores_a_fragment_without_touching_history() {
    let (_temp, mut service, ids) = graph_multi_node_fixture();
    // Nothing has been copied yet.
    assert!(!service.graphs().has_graph_clipboard());

    // Select two nodes and copy them.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[0], ids[1]], false);
    let history_before = service.snapshot().undo_label.clone();
    let copied = service.graphs_mut().copy_graph_selection();
    assert_eq!(copied.status, EditorCommandStatus::Succeeded);

    // The clipboard now holds the fragment, and copy authored no document
    // change -- undo history is untouched.
    assert!(service.graphs().has_graph_clipboard());
    assert_eq!(service.snapshot().undo_label, history_before);

    // Its authored bounds span the two nodes: (0,0) and (200,0) -> min (0,0).
    let bounds = service.graphs().graph_clipboard_bounds().unwrap();
    assert_eq!(bounds[0], 0.0);
    assert_eq!(bounds[1], 0.0);
}

#[test]
fn paste_commits_a_single_undo_step_and_selects_the_copies() {
    let (_temp, mut service, ids) = graph_multi_node_fixture();
    assert_eq!(
        service
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );

    service
        .graphs_mut()
        .select_graph_elements(vec![ids[0], ids[1]], false);
    service.graphs_mut().copy_graph_selection();
    let (result, outcome) = service.graphs_mut().paste_graph_clipboard([40.0, 40.0]);
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let outcome = outcome.unwrap();

    // Two unconnected nodes were pasted (no edge rides along).
    let created: Vec<GraphElementId> = outcome
        .created
        .iter()
        .copied()
        .filter(|element| matches!(element, GraphElementId::Node(_)))
        .collect();
    assert_eq!(created.len(), 2);

    let snapshot = service.graphs().graph_snapshot().unwrap();
    assert_eq!(snapshot.document.nodes.len(), 5);
    // The pasted nodes replaced the selection.
    assert_eq!(snapshot.view.selection.len(), 2);
    assert!(
        created
            .iter()
            .all(|element| snapshot.view.selection.contains(element))
    );

    // ONE undo removes BOTH pasted nodes at once -- proving one transaction.
    assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(
        service
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .len(),
        3
    );
}

#[test]
fn duplicate_offsets_selects_copies_and_leaves_the_clipboard_untouched() {
    let (_temp, mut service, ids) = graph_multi_node_fixture();

    // Prime the clipboard with node C (at 400,0) so we can prove duplicate
    // does not overwrite it.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[2]], false);
    service.graphs_mut().copy_graph_selection();
    let clipboard_before = service.graphs().graph_clipboard_bounds();
    assert_eq!(clipboard_before.unwrap()[0], 400.0);

    // Select node A (at 0,0) and duplicate it with the fixed [40,40] nudge.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[0]], false);
    let (result, outcome) = service.graphs_mut().duplicate_graph_selection([40.0, 40.0]);
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let outcome = outcome.unwrap();

    let created: Vec<GraphElementId> = outcome
        .created
        .iter()
        .copied()
        .filter(|element| matches!(element, GraphElementId::Node(_)))
        .collect();
    assert_eq!(created.len(), 1);
    let GraphElementId::Node(new_id) = created[0] else {
        unreachable!("filtered to nodes")
    };

    let snapshot = service.graphs().graph_snapshot().unwrap();
    // The original moved nowhere; the duplicate landed at (0,0)+[40,40].
    assert_eq!(
        snapshot.document.node(new_id).unwrap().position,
        [40.0, 40.0]
    );
    // The duplicate became the selection.
    assert_eq!(
        snapshot.view.selection,
        [created[0]]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
    );

    // The stored clipboard still holds node C -- duplicate used a LOCAL copy.
    assert!(service.graphs().has_graph_clipboard());
    assert_eq!(service.graphs().graph_clipboard_bounds(), clipboard_before);
}

#[test]
fn empty_copy_and_empty_paste_and_bad_offset_fail_cleanly() {
    let (_temp, mut service, ids) = graph_multi_node_fixture();

    // Copying with nothing selected is a clean no-op; the clipboard stays
    // empty.
    assert_eq!(
        service.graphs_mut().copy_graph_selection().status,
        EditorCommandStatus::NoOp
    );
    assert!(!service.graphs().has_graph_clipboard());

    // Pasting an empty clipboard is a no-op that authors no change.
    let nodes_before = service
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .nodes
        .len();
    let (paste, outcome) = service.graphs_mut().paste_graph_clipboard([40.0, 40.0]);
    assert_eq!(paste.status, EditorCommandStatus::NoOp);
    assert!(outcome.is_none());
    assert_eq!(
        service
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .len(),
        nodes_before
    );

    // Duplicating with nothing selected is likewise a no-op.
    let (dup, dup_outcome) = service.graphs_mut().duplicate_graph_selection([40.0, 40.0]);
    assert_eq!(dup.status, EditorCommandStatus::NoOp);
    assert!(dup_outcome.is_none());

    // A non-finite offset is a validation failure, not a panic.
    service
        .graphs_mut()
        .select_graph_elements(vec![ids[0]], false);
    service.graphs_mut().copy_graph_selection();
    let (bad, bad_outcome) = service.graphs_mut().paste_graph_clipboard([f32::NAN, 0.0]);
    assert_eq!(bad.status, EditorCommandStatus::Failed);
    assert!(bad_outcome.is_none());
}
