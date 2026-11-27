//! An audio graph, created from the package's hub and edited through the
//! shared graph pipeline: the window keeps no graph document of its own.

use super::*;
use acacia_graph_editor::session::GraphEditing;

const GRAPH_PATH: &str = "assets/graphs/tone.acaciadata";

fn node_count(thread: &SessionThread) -> usize {
    thread
        .handle()
        .with_session(|session| {
            session
                .graphs()
                .graph_snapshot()
                .map_or(0, |graph| graph.document.nodes.len())
        })
        .unwrap()
}

#[test]
fn an_audio_graph_authors_through_the_shared_pipeline() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);

    editor.type_into("audio-new-name", "tone");
    editor.click("audio-new-graph");
    editor.settle("the hub creates the graph", |editor| {
        editor.file(GRAPH_PATH).exists() && node_count(&editor.thread) > 0
    });
    let created = editor.disk(GRAPH_PATH);
    assert!(created.contains("acacia.audio"), "{created}");
    assert_eq!(editor.shown("audio-hub-status"), "");
    let nodes = node_count(&editor.thread);

    // Edit: one transaction, one undo step, and the file holds each state.
    let added = editor
        .thread
        .handle()
        .with_session(|session| {
            let kind = session
                .graphs()
                .graph_node_create_options()
                .first()
                .expect("the schema offers nodes")
                .kind
                .clone();
            session
                .graphs_mut()
                .create_graph_node(&kind, 400.0, 200.0)
                .0
                .is_success()
        })
        .unwrap();
    assert!(added);
    assert_eq!(node_count(&editor.thread), nodes + 1);
    let edited = editor.disk(GRAPH_PATH);
    assert_ne!(edited, created);

    let undone = editor
        .thread
        .handle()
        .command(|session| session.undo())
        .unwrap();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(node_count(&editor.thread), nodes);
    assert_eq!(editor.disk(GRAPH_PATH), created);
    let redone = editor
        .thread
        .handle()
        .command(|session| session.redo())
        .unwrap();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(node_count(&editor.thread), nodes + 1);
    assert_eq!(editor.disk(GRAPH_PATH), edited);

    // Reopen from the file.
    let asset = editor
        .thread
        .handle()
        .with_session(|session| {
            let asset = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == GRAPH_PATH)
                .map(|asset| asset.id.clone())
                .unwrap();
            assert!(session.graphs_mut().close_graph_asset().is_success());
            assert!(session.graphs().graph_snapshot().is_none());
            assert!(session.graphs_mut().open_graph_asset(&asset).is_success());
            asset
        })
        .unwrap();
    assert!(!asset.is_empty());
    assert_eq!(node_count(&editor.thread), nodes + 1);

    // An edit from outside is not overwritten by the next transaction.
    let theirs = format!("# Theirs.\n{edited}");
    editor.write_outside(GRAPH_PATH, &theirs);
    let refused = editor
        .thread
        .handle()
        .with_session(|session| {
            let kind = session.graphs().graph_node_create_options()[0].kind.clone();
            session
                .graphs_mut()
                .create_graph_node(&kind, 500.0, 200.0)
                .0
                .is_success()
        })
        .unwrap();
    assert!(!refused, "the graph refuses to write over the outside edit");
    assert_eq!(editor.disk(GRAPH_PATH), theirs);
    editor.stop();
}

/// A clip naming an asset the project does not have keeps the graph's source
/// and fails its import with the reason, which the graph panel shows.
#[test]
fn a_clip_naming_a_missing_asset_fails_the_import_with_the_reason() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.type_into("audio-new-name", "tone");
    editor.click("audio-new-graph");
    editor.settle("the hub creates the graph", |editor| {
        editor.file(GRAPH_PATH).exists() && node_count(&editor.thread) > 0
    });

    let missing = acacia_core::AssetId::new();
    let (state, shown) = editor
        .thread
        .handle()
        .with_session(move |session| {
            let kind = session
                .graphs()
                .graph_node_create_options()
                .into_iter()
                .find(|option| option.label == "Clip")
                .expect("the schema offers a clip")
                .kind;
            let (result, outcome) = session.graphs_mut().create_graph_node(&kind, 400.0, 200.0);
            assert!(result.is_success(), "{result:?}");
            let node = outcome
                .unwrap()
                .created
                .into_iter()
                .find_map(|element| match element {
                    acacia_graph::GraphElementId::Node(node) => Some(node),
                    _ => None,
                })
                .expect("the edit made a node");
            let (result, outcome) = session.graphs_mut().set_graph_node_property(
                node,
                acacia_graph::DescriptorKey::new("acacia.audio.property.clip").unwrap(),
                Some(acacia_graph::GraphValue::Asset(
                    acacia_graph::GraphAssetValue {
                        asset: missing,
                        expected: None,
                    },
                )),
            );
            assert!(result.is_success(), "{result:?}");
            let shown = session.graphs().graph_snapshot().unwrap().import_state;
            (outcome.unwrap().import_state, shown)
        })
        .unwrap();
    let acacia_graph_editor::graph_authoring::GraphImportState::Failed(reason) = state else {
        panic!("The import took a clip that does not exist: {state:?}");
    };
    assert!(reason.contains(&missing.to_string()), "{reason}");
    assert!(
        matches!(
            shown,
            acacia_graph_editor::graph_authoring::GraphImportState::Failed(_)
        ),
        "{shown:?}"
    );
    assert!(editor.disk(GRAPH_PATH).contains(&missing.to_string()));
    editor.stop();
}

/// The shared pipeline refuses a graph name in use. The hub says so, the graph
/// that has the name is left alone, and the hub keeps working.
#[test]
fn a_duplicate_graph_name_reports_in_the_hub() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.type_into("audio-new-name", "tone");
    editor.click("audio-new-graph");
    editor.settle("the hub creates the graph", |editor| {
        editor.file(GRAPH_PATH).exists()
    });
    let created = editor.disk(GRAPH_PATH);
    editor.click("audio-new-graph");
    editor.settle("the second creation is refused", |editor| {
        !editor.shown("audio-hub-status").is_empty()
    });
    assert_eq!(editor.disk(GRAPH_PATH), created);
    editor.type_into("audio-new-name", "other");
    editor.click("audio-new-graph");
    editor.settle("a free name going through", |editor| {
        editor.file("assets/graphs/other.acaciadata").exists()
    });
    editor.stop();
}
