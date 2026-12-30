use std::collections::BTreeSet;

use super::*;
use acacia_behavior::authoring::BehaviorGraphDescriptorKeys as Keys;
use acacia_editor_rs::{CodeLoadReason, LinkedEditorSession, LinkedEditors, Value, json};
use acacia_graph::{GraphDiagnostic, GraphElementId, GraphId, NodeId, descriptor};
use tempfile::TempDir;

const PLUGIN: &str = "acacia_behavior_editor";
const PLAY_SPRITE_CLIP: &str = "acacia.animation2d.play-sprite-clip";
const PLAY_MONTAGE: &str = "acacia.animation3d.play-montage";
const STOP_PLAYBACK: &str = "acacia.animation.stop-playback";

fn task_kind(id: &str) -> String {
    format!("{}{id}", Keys::TASK_KIND_PREFIX)
}

fn offers(schema: &GraphSchema, task: &str) -> bool {
    let kind = descriptor(&task_kind(task)).expect("a node kind key");
    schema.node_kind(&kind.key).is_some()
}

/// A root with a tree whose one node plays a sprite clip.
fn sprite_graph() -> (GraphDocument, NodeId) {
    let schema = BehaviorGraph.schema();
    let mut graph = GraphDocument::new(GraphId::new(), schema.domain.clone(), schema.version);
    for kind in [Keys::NODE_ROOT, Keys::NODE_BT, &task_kind(PLAY_SPRITE_CLIP)] {
        let kind = descriptor(kind).expect("a node kind key");
        let node = schema
            .node_kind(&kind.key)
            .expect("the schema has the kind")
            .instantiate([0.0, 0.0], graph.nodes.last())
            .expect("the node stands in the one before it");
        graph.nodes.push(node);
    }
    let task = graph.nodes.last().expect("the task node").id;
    (graph, task)
}

/// An editor session with this crate's extensions and a project open.
struct Editor {
    session: LinkedEditorSession,
    project: TempDir,
}

impl Editor {
    fn with_packages(packages: &[&str]) -> Self {
        let project = tempfile::tempdir().expect("a project folder");
        let manifest = format!("[project]\n[engine]\nversion = \"test\"\n[engine.packages]\nenabled = {packages:?}\n");
        std::fs::write(project.path().join("test-project.acaprj"), manifest).expect("the manifest is written");
        let session = LinkedEditorSession::default();
        let failures = session
            .initialize(
                &BTreeSet::from([PLUGIN.to_owned()]),
                Some(project.path()),
                &Value::Null,
                CodeLoadReason::Initial,
                Box::new(|_| {
                    Err(acacia_editor_protocol::EditorHostError {
                        kind: acacia_editor_protocol::EditorHostErrorKind::HostFailure,
                        message: "no host in this test".into(),
                    })
                }),
            )
            .expect("the session starts");
        assert_eq!(failures, json!([]));
        Self { session, project }
    }

    fn schema(&self) -> GraphSchema {
        let mut reply = self
            .session
            .call("graphSchemas", &Value::Null)
            .expect("the schemas are read");
        assert_eq!(reply["failures"], json!([]));
        serde_json::from_value(reply["schemas"][0].take()).expect("the behavior schema")
    }

    fn problems(&self, graph: &GraphDocument) -> Vec<GraphDiagnostic> {
        let arguments = json!({ "domain": "acacia.behavior", "graph": graph });
        let reply = self
            .session
            .call("graphValidate", &arguments)
            .expect("the graph is checked");
        serde_json::from_value(reply).expect("the diagnostics")
    }
}

fn find<'a>(problems: &'a [GraphDiagnostic], code: &str) -> Option<&'a GraphDiagnostic> {
    problems.iter().find(|problem| problem.code == code)
}

#[test]
fn every_engine_task_is_offered_with_no_project_open() {
    let schema = BehaviorGraph.schema();

    for task in [STOP_PLAYBACK, PLAY_SPRITE_CLIP, PLAY_MONTAGE] {
        assert!(offers(&schema, task), "{task}");
    }
}

#[test]
fn a_project_without_the_2d_animation_package_has_no_sprite_task() {
    let editor = Editor::with_packages(&["acacia-behavior", "acacia-animation3d"]);

    let schema = editor.schema();
    assert!(!offers(&schema, PLAY_SPRITE_CLIP));
    assert!(offers(&schema, PLAY_MONTAGE));
    assert!(offers(&schema, STOP_PLAYBACK));

    let (graph, task) = sprite_graph();
    let problems = editor.problems(&graph);
    let absent = find(&problems, "behavior.task_absent").expect("the task is refused");
    assert_eq!(absent.element, Some(GraphElementId::Node(task)));
    assert_eq!(
        absent.message,
        format!("no engine package of this project has task '{PLAY_SPRITE_CLIP}'")
    );
}

#[test]
fn a_project_with_the_2d_animation_package_has_its_sprite_tasks() {
    let editor = Editor::with_packages(&["acacia-behavior", "acacia-animation2d"]);

    let schema = editor.schema();
    assert!(offers(&schema, PLAY_SPRITE_CLIP));
    assert!(offers(&schema, STOP_PLAYBACK));
    assert!(!offers(&schema, PLAY_MONTAGE));

    let (graph, _) = sprite_graph();
    assert_eq!(find(&editor.problems(&graph), "behavior.task_absent"), None);
}

#[test]
fn a_project_with_no_animation_package_has_no_engine_task() {
    let schema = Editor::with_packages(&["acacia-behavior"]).schema();

    for task in [STOP_PLAYBACK, PLAY_SPRITE_CLIP, PLAY_MONTAGE] {
        assert!(!offers(&schema, task), "{task}");
    }
}

#[test]
fn a_manifest_that_cannot_be_read_is_named_and_blames_no_task() {
    let editor = Editor::with_packages(&["acacia-behavior"]);
    std::fs::write(editor.project.path().join("test-project.acaprj"), "[project").expect("the manifest breaks");

    let (graph, _) = sprite_graph();
    let problems = editor.problems(&graph);

    assert_eq!(find(&problems, "behavior.task_absent"), None);
    let broken = find(&problems, "behavior.project_manifest_broken").expect("the manifest is named");
    assert!(
        broken
            .message
            .starts_with("cannot tell which engine tasks this project has: failed to parse project manifest"),
        "{}",
        broken.message
    );
}
