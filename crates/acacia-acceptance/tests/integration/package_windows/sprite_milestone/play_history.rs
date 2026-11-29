use super::*;

/// Make an edit to the graph and to the clip after a world edit, then take all three back and
/// bring them again. Returns the graph and the clip as they end.
pub(super) fn undo_and_redo(
    editor: &Rc<EditorServices>,
    project: &Path,
    clip: &str,
    graph: &str,
    machine: &Machine,
) -> (GraphDocument, Vec<u8>) {
    let mut session = editor.session().borrow_mut();
    let source = project.join(super::super::CLIP_PATH);
    let opened = session.graphs_mut().open_graph_asset(graph);
    assert!(opened.is_success(), "{}", opened.message);
    let before_graph = session.graphs().graph_snapshot().unwrap();
    set_text(
        &mut session,
        machine.tree,
        Keys::PROPERTY_NAME,
        "StrikeTree",
    );
    let after_graph = session.graphs().graph_snapshot().unwrap();
    assert_ne!(after_graph.document, before_graph.document);
    assert_eq!(saved(&after_graph.source_path), after_graph.document);
    let before_clip = std::fs::read(&source).unwrap();
    add_clip_key_edit(&mut session, clip);
    let after_clip = std::fs::read(&source).unwrap();
    assert_ne!(after_clip, before_clip);

    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), before_clip);
    // Selecting the clip is a step of its own, and it closed the graph's editor.
    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().selected_asset_id, graph);
    assert!(session.undo().is_success());
    assert_eq!(saved(&before_graph.source_path), before_graph.document);
    let opened = session.graphs_mut().open_graph_asset(graph);
    assert!(opened.is_success(), "{}", opened.message);
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document,
        before_graph.document
    );

    assert!(session.redo().is_success());
    let redone = session.graphs().graph_snapshot().unwrap();
    assert_eq!(redone.document, after_graph.document);
    assert_eq!(saved(&redone.source_path), after_graph.document);
    assert!(session.redo().is_success());
    assert_eq!(session.snapshot().selected_asset_id, clip);
    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), after_clip);

    imported(&session);
    (after_graph.document, after_clip)
}
