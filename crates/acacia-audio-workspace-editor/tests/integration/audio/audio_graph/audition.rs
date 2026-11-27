//! The audition in the running editor. What the engine renders is proved in the
//! package's own tests; here the running graph follows the session's edits.

use super::*;
use acacia_graph_editor::session::GraphEditing;

const START: &str = "graph-audition-start";
const STOP: &str = "graph-audition-stop";
const STATUS: &str = "graph-audition-status";

fn settle_status(editor: &mut Documents, status: &str) {
    editor.settle(&format!("the audition says {status}"), |editor| {
        editor.shown(STATUS) == status
    });
}

#[test]
fn an_audition_replaces_the_running_graph_with_each_edit() {
    let _turn = managed_session_turn();
    let mut editor = open_window();

    settle_status(&mut editor, "Stopped.");
    editor.click(START);
    editor.settle("the window asks for a graph", |editor| {
        editor.shown("graph-status").contains("Open an Audio Graph")
    });
    settle_status(&mut editor, "Stopped.");

    new_empty_graph(&mut editor);
    editor.click(START);
    settle_status(&mut editor, "Playing version 1.");

    // An output with nothing to play cannot take over from the running graph.
    let oscillator = add(&editor, "Oscillator", [100.0, 40.0]);
    let output = add(&editor, "Output (Audio)", [420.0, 40.0]);
    editor.settle("the audition keeps the running graph", |editor| {
        editor.shown(STATUS).starts_with("Kept the running graph: ")
    });
    connect(&editor, (oscillator, "audio"), (output, "in"));
    settle_status(&mut editor, "Playing version 2.");

    // Each edit of a graph that compiles is the next version.
    set_text(&editor, oscillator, "options.frequency", "880.0");
    settle_status(&mut editor, "Playing version 3.");

    // A version that does not compile leaves the last one sounding, with why.
    let wire = GraphElementId::Edge(graph(&editor).document.edges[0].id);
    command(&editor, move |session| {
        session.graphs_mut().delete_graph_elements(vec![wire]).0
    });
    editor.settle("the audition says why it kept the graph", |editor| {
        editor
            .shown(STATUS)
            .starts_with("Kept the running graph: audio.output_source:")
    });

    // Undo is an edit too.
    undo(&editor);
    settle_status(&mut editor, "Playing version 4.");

    editor.click(STOP);
    settle_status(&mut editor, "Stopped.");
    set_text(&editor, oscillator, "options.frequency", "220.0");
    editor.click(START);
    settle_status(&mut editor, "Playing version 1.");
    editor.stop();
}

/// The game takes the output, and an audition does not start under it.
#[test]
fn play_ends_an_audition_and_refuses_a_new_one() {
    let _turn = managed_session_turn();
    let mut editor = open_window();
    with_session(&editor, |session| {
        assert!(session.new_world(None).is_success());
        session
            .install_play_backend(crate::transport::Backend::default())
            .unwrap();
    });
    new_empty_graph(&mut editor);
    editor.click(START);
    settle_status(&mut editor, "Playing version 1.");

    with_session(&editor, |session| {
        assert!(session.enter_play_mode().unwrap().is_success());
    });
    settle_status(&mut editor, "Stopped.");
    editor.click(START);
    editor.settle("the window says why", |editor| {
        editor
            .shown("graph-status")
            .contains("wait while the game plays")
    });
    assert_eq!(editor.shown(STATUS), "Stopped.");

    with_session(&editor, |session| {
        assert!(session.exit_play_mode().unwrap().is_success());
    });
    editor.click(START);
    settle_status(&mut editor, "Playing version 1.");
    editor.stop();
}
