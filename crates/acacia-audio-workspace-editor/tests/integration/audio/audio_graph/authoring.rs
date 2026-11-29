//! Building a graph up from nothing with the palette, and the file holding each
//! step of it.

use acacia_graph::{GraphCommand, GraphGroup, GraphNote, GroupId, NoteId};
use acacia_graph_editor::session::GraphEditing;

use super::*;

fn reopen(editor: &Documents) {
    with_session(editor, |session| {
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
    });
}

#[test]
fn a_blank_graph_grows_and_keeps_its_layout_through_undo_and_reopen() {
    let _turn = managed_session_turn();
    let mut editor = open_window();

    new_empty_graph(&mut editor);
    let blank = editor.disk(GRAPH_PATH);
    let empty = graph(&editor);
    assert!(empty.document.nodes.is_empty());
    assert_eq!(empty.import_state, GraphImportState::Imported);
    assert!(
        has_diagnostic(&empty, "audio.empty"),
        "{:?}",
        empty.diagnostics
    );
    assert_eq!(editor.shown("graph-status"), "");

    let oscillator = add(&editor, "Oscillator", [100.0, 40.0]);
    let output = add(&editor, "Output (Audio)", [420.0, 60.0]);
    connect(&editor, (oscillator, "audio"), (output, "in"));
    let wired = graph(&editor);
    assert_eq!(wired.document.edges.len(), 1);
    assert_eq!(wired.import_state, GraphImportState::Imported);
    assert!(!has_diagnostic(&wired, "audio.empty"));

    // Pins are typed: a value does not reach a wire of audio.
    let constant = add(&editor, "Constant (Float)", [100.0, 200.0]);
    let refused = try_connect(&editor, (constant, "out"), (output, "in"));
    assert!(!refused.is_success(), "{refused:?}");
    let number = add(&editor, "Output (Float)", [420.0, 200.0]);
    connect(&editor, (constant, "out"), (number, "in"));

    let group = GroupId::new();
    let note = NoteId::new();
    command(&editor, move |session| {
        session
            .graphs_mut()
            .apply_graph_commands(
                "Arrange",
                vec![
                    GraphCommand::CreateGroup {
                        group: GraphGroup {
                            id: group,
                            title: "Voice".to_owned(),
                            bounds: [80.0, 20.0, 300.0, 120.0],
                            members: vec![oscillator],
                            extensions: Default::default(),
                        },
                    },
                    GraphCommand::CreateNote {
                        note: GraphNote {
                            id: note,
                            title: Some("Why".to_owned()),
                            text: "A plain tone.".to_owned(),
                            position: [100.0, 300.0],
                            size: [160.0, 60.0],
                            extensions: Default::default(),
                        },
                    },
                ],
            )
            .0
    });
    let arranged = graph(&editor);
    let arranged_file = editor.disk(GRAPH_PATH);
    assert_ne!(arranged_file, blank);

    // Copy and paste: a new node beside the old one, in one undo step.
    command(&editor, move |session| {
        session
            .graphs_mut()
            .select_graph_element(Some(GraphElementId::Node(oscillator)), false)
    });
    command(&editor, |session| {
        session.graphs_mut().copy_graph_selection()
    });
    command(&editor, |session| {
        session.graphs_mut().paste_graph_clipboard([40.0, 40.0]).0
    });
    let pasted = graph(&editor);
    assert_eq!(
        pasted.document.nodes.len(),
        arranged.document.nodes.len() + 1
    );
    let copy = pasted
        .document
        .nodes
        .iter()
        .find(|node| arranged.document.nodes.iter().all(|old| old.id != node.id))
        .unwrap();
    assert_eq!(copy.kind, node_of(&arranged, oscillator).kind);
    assert_eq!(copy.position, [140.0, 80.0]);
    assert_eq!(pasted.import_state, GraphImportState::Imported);
    let pasted_file = editor.disk(GRAPH_PATH);

    undo(&editor);
    assert_eq!(graph(&editor).document, arranged.document);
    assert_eq!(editor.disk(GRAPH_PATH), arranged_file);
    redo(&editor);
    assert_eq!(graph(&editor).document, pasted.document);
    assert_eq!(editor.disk(GRAPH_PATH), pasted_file);
    undo(&editor);

    // Reopen: the file has the layout, not just the wiring.
    reopen(&editor);
    let reopened = graph(&editor);
    assert_eq!(reopened.document, arranged.document);
    assert_eq!(node_of(&reopened, oscillator).position, [100.0, 40.0]);
    assert_eq!(node_of(&reopened, output).position, [420.0, 60.0]);
    assert_eq!(reopened.document.groups[0].members, vec![oscillator]);
    assert_eq!(reopened.document.notes[0].text, "A plain tone.");
    assert_eq!(reopened.import_state, GraphImportState::Imported);
    editor.stop();
}

/// A clip comes from a path in the window, and the import knows the graph needs
/// it.
#[test]
fn a_clip_chosen_by_path_becomes_a_dependency_of_the_graph() {
    let _turn = managed_session_turn();
    let mut editor = open_window();
    new_empty_graph(&mut editor);

    let clip = add(&editor, "Clip", [100.0, 40.0]);
    let output = add(&editor, "Output (Audio)", [420.0, 40.0]);
    connect(&editor, (clip, "audio"), (output, "in"));
    let unset = graph(&editor);
    assert!(matches!(unset.import_state, GraphImportState::Failed(_)));
    assert!(
        has_diagnostic(&unset, "audio.asset_unset"),
        "{:?}",
        unset.diagnostics
    );

    // With nothing selected, or no such asset, the window says so.
    command(&editor, |session| {
        session.graphs_mut().select_graph_element(None, false)
    });
    editor.click("graph-set-clip");
    editor.settle("the window asks for a node", |editor| {
        editor.shown("graph-status").contains("Select a node")
    });
    command(&editor, move |session| {
        session
            .graphs_mut()
            .select_graph_element(Some(GraphElementId::Node(clip)), false)
    });
    editor.type_into("graph-clip-path", "assets/none.wav");
    editor.click("graph-set-clip");
    editor.settle("the window reports the path", |editor| {
        editor.shown("graph-status").contains("assets/none.wav")
    });

    editor.type_into("graph-clip-path", CLIP_PATH);
    editor.click("graph-set-clip");
    editor.settle("the clip is set", |editor| {
        graph(editor).import_state == GraphImportState::Imported
    });
    assert_eq!(editor.shown("graph-status"), "");
    let (clip_id, graph_id) = with_session(&editor, |session| {
        let snapshot = session.snapshot();
        let id = |path: &str| {
            snapshot
                .assets
                .iter()
                .find(|asset| asset.path == path)
                .map(|asset| asset.id.clone())
                .unwrap()
        };
        (id(CLIP_PATH), id(GRAPH_PATH))
    });
    assert!(editor.disk(GRAPH_PATH).contains(&clip_id));

    let store = acacia_asset::ProjectImportStore::open(editor.project.path()).unwrap();
    let manifest = store
        .manifest(&acacia_asset::ImportTarget::default())
        .unwrap();
    let needs = manifest.dependencies_of(graph_id.parse().unwrap());
    assert_eq!(needs, [clip_id.parse().unwrap()]);
    editor.stop();
}

/// The tables the palette gives a row to edit as text reach the file and the
/// import, and a bad one is the import's complaint, with undo the way back.
#[test]
fn a_table_property_edits_as_text() {
    let _turn = managed_session_turn();
    let mut editor = open_window();
    new_empty_graph(&mut editor);

    let start = add(&editor, "On Start", [0.0, 0.0]);
    let modal = add(&editor, "Modal Impact", [200.0, 0.0]);
    let wind = add(&editor, "Wind", [200.0, 200.0]);
    let effect = add(&editor, "Effect", [400.0, 200.0]);
    let mix = add(&editor, "Mix", [600.0, 0.0]);
    let output = add(&editor, "Output (Audio)", [800.0, 0.0]);
    connect(&editor, (start, "out"), (modal, "strike"));
    connect(&editor, (wind, "audio"), (effect, "audio"));
    connect(&editor, (modal, "audio"), (mix, "in_0"));
    connect(&editor, (effect, "audio"), (mix, "in_1"));
    connect(&editor, (mix, "audio"), (output, "in"));
    assert_eq!(graph(&editor).import_state, GraphImportState::Imported);

    set_text(
        &editor,
        modal,
        "options.modes",
        "[{ frequency = 321.5, decay = 0.5, gain = 0.25 }]",
    );
    assert_eq!(graph(&editor).import_state, GraphImportState::Imported);
    assert!(editor.disk(GRAPH_PATH).contains("321.5"));

    set_text(
        &editor,
        effect,
        "effect",
        "{ effect = { type = \"Gain\", gain_db = -6.5 } }",
    );
    assert_eq!(graph(&editor).import_state, GraphImportState::Imported);
    assert!(editor.disk(GRAPH_PATH).contains("-6.5"));

    set_text(
        &editor,
        modal,
        "options.modes",
        "[{ frequency = \"high\" }]",
    );
    let bad = graph(&editor);
    assert!(matches!(bad.import_state, GraphImportState::Failed(_)));
    assert!(
        has_diagnostic(&bad, "audio.node_properties"),
        "{:?}",
        bad.diagnostics
    );
    undo(&editor);
    assert_eq!(graph(&editor).import_state, GraphImportState::Imported);
    assert!(editor.disk(GRAPH_PATH).contains("321.5"));
    editor.stop();
}

/// A graph that stops compiling keeps its source and its last import, says why
/// on the graph, and undo brings it back.
#[test]
fn a_graph_that_stops_compiling_says_why_and_undoes() {
    let _turn = managed_session_turn();
    let mut editor = open_window();
    new_empty_graph(&mut editor);

    let oscillator = add(&editor, "Oscillator", [100.0, 40.0]);
    let output = add(&editor, "Output (Audio)", [420.0, 40.0]);
    connect(&editor, (oscillator, "audio"), (output, "in"));
    let good = graph(&editor);
    assert_eq!(good.import_state, GraphImportState::Imported);
    let good_file = editor.disk(GRAPH_PATH);

    let wire = GraphElementId::Edge(good.document.edges[0].id);
    command(&editor, move |session| {
        session.graphs_mut().delete_graph_elements(vec![wire]).0
    });
    let broken = graph(&editor);
    let GraphImportState::Failed(reason) = &broken.import_state else {
        panic!(
            "an output with nothing to play imported: {:?}",
            broken.import_state
        );
    };
    assert!(reason.contains("audio.output_source"), "{reason}");
    assert!(has_diagnostic(&broken, "audio.output_source"));
    assert_ne!(editor.disk(GRAPH_PATH), good_file, "the edit is saved");

    undo(&editor);
    assert_eq!(graph(&editor).import_state, GraphImportState::Imported);
    assert_eq!(graph(&editor).document, good.document);
    assert_eq!(editor.disk(GRAPH_PATH), good_file);
    editor.stop();
}
