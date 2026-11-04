//! Audio graph authoring and audition in the running editor: the shared graph
//! pipeline with the audio palette, the window for what its panel has no control
//! for, and an audition that follows each edit of the open graph.

use acacia_audio_editor::preview::{PreviewOutput, set_preview_output};
use acacia_editor::graph_authoring::{GraphEditorSnapshot, GraphImportState};
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_graph::{GraphElementId, GraphNode, NodeId, PortDirection};

use crate::audio_documents::Documents;
use crate::*;

#[path = "audio_graph/audition.rs"]
mod audition;
#[path = "audio_graph/authoring.rs"]
mod authoring;

const WINDOW: &str = "acacia-audio.graph";
const GRAPH_PATH: &str = "assets/graphs/blank.acaciadata";
const CLIP_PATH: &str = "assets/step.wav";

fn open_window() -> Documents {
    let editor = Documents::package_window(WINDOW, |_| {});
    editor
        .thread
        .handle()
        .with_services(|_| set_preview_output(PreviewOutput::Manual))
        .unwrap();
    editor
}

fn canvas(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(id).is_some())
        .map(|(canvas, _)| *canvas)
}

fn type_into(editor: &mut Documents, id: &str, value: &str) {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    let canvas = canvas(editor, id).unwrap();
    let source = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
    };
    type_field(&mut editor.app, canvas, &source, value);
}

fn click(editor: &mut Documents, id: &str) {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    let canvas = canvas(editor, id).unwrap();
    let center = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&editor.app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

fn with_session<T: Send + 'static>(
    editor: &Documents,
    job: impl FnOnce(&mut EditorSession) -> T + Send + 'static,
) -> T {
    editor.thread.handle().with_session(job).unwrap()
}

fn command(
    editor: &Documents,
    job: impl FnOnce(&mut EditorSession) -> EditorCommandResult + Send + 'static,
) {
    let result = editor.thread.handle().command(job).unwrap();
    assert!(result.is_success(), "{result:?}");
}

fn graph(editor: &Documents) -> GraphEditorSnapshot {
    with_session(editor, |session| session.graph_snapshot()).expect("a graph is open")
}

fn disk(editor: &Documents, path: &str) -> String {
    std::fs::read_to_string(editor.project.path().join(path)).unwrap_or_default()
}

/// A blank graph, from the window, open in the graph panel.
fn new_empty_graph(editor: &mut Documents) {
    type_into(editor, "graph-new-name", "blank");
    click(editor, "graph-new-empty");
    editor.settle("the window creates the graph", |editor| {
        !disk(editor, GRAPH_PATH).is_empty()
            && with_session(editor, |session| session.graph_snapshot().is_some())
    });
}

/// Add the palette's entry `label` at `position`, as the panel's menu does.
fn add(editor: &Documents, label: &'static str, position: [f32; 2]) -> NodeId {
    with_session(editor, move |session| {
        let kind = session
            .graph_node_create_options()
            .into_iter()
            .find(|option| option.label == label)
            .unwrap_or_else(|| panic!("the palette offers no {label}"))
            .kind;
        let (result, outcome) = session.create_graph_node(&kind, position[0], position[1]);
        assert!(result.is_success(), "{label}: {result:?}");
        outcome
            .unwrap()
            .created
            .into_iter()
            .find_map(|element| match element {
                GraphElementId::Node(node) => Some(node),
                _ => None,
            })
            .expect("the edit made a node")
    })
}

fn node_of(snapshot: &GraphEditorSnapshot, id: NodeId) -> &GraphNode {
    snapshot
        .document
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("the node is in the graph")
}

fn port_of(node: &GraphNode, direction: PortDirection, pin: &str) -> String {
    let suffix = format!(".{pin}");
    node.ports
        .iter()
        .find(|port| port.direction == direction && port.definition.key.as_str().ends_with(&suffix))
        .unwrap_or_else(|| panic!("{} has no pin '{pin}'", node.kind.key))
        .id
        .to_string()
}

/// Try to wire `from`'s output pin to `to`'s input pin, as dragging one does.
fn try_connect(
    editor: &Documents,
    from: (NodeId, &str),
    to: (NodeId, &str),
) -> EditorCommandResult {
    let snapshot = graph(editor);
    let output = port_of(node_of(&snapshot, from.0), PortDirection::Output, from.1);
    let input = port_of(node_of(&snapshot, to.0), PortDirection::Input, to.1);
    with_session(editor, move |session| {
        session.connect_graph_ports(&output, &input).0
    })
}

fn connect(editor: &Documents, from: (NodeId, &str), to: (NodeId, &str)) {
    let result = try_connect(editor, from, to);
    assert!(result.is_success(), "{result:?}");
}

fn property(field: &str) -> String {
    format!("acacia.audio.property.{field}")
}

/// Set a property from text, as the panel's row does.
fn set_text(editor: &Documents, node: NodeId, field: &str, value: &str) {
    let (node, property, value) = (node.to_string(), property(field), value.to_owned());
    command(editor, move |session| {
        session
            .set_graph_node_property_by_text(&node, &property, &value)
            .0
    });
}

fn has_diagnostic(snapshot: &GraphEditorSnapshot, code: &str) -> bool {
    snapshot.diagnostics.iter().any(|found| found.code == code)
}

fn undo(editor: &Documents) {
    command(editor, |session| session.undo());
}

fn redo(editor: &Documents) {
    command(editor, |session| session.redo());
}
