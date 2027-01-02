//! The acacia-rendering package's editor, linked into the editor like any
//! package editor: the Shader Graph schema reaches the session through the
//! extension load, and its connection rule and validation run in its code.

#[cfg(any(feature = "acacia-behavior", feature = "acacia-rendering3d"))]
use acacia_graph_editor::session::GraphEditing;
use std::{path::Path, rc::Rc};

#[cfg(feature = "acacia-rendering3d")]
use acacia_core::DiagnosticSeverity;
#[cfg(feature = "acacia-rendering3d")]
use acacia_editor::session::AssetCreation;
use acacia_editor::session::EditorSession;
#[cfg(any(feature = "acacia-behavior", feature = "acacia-rendering3d"))]
use acacia_graph::{GraphElementId, GraphNode};
#[cfg(feature = "acacia-rendering3d")]
use acacia_graph_editor::graph_authoring::GraphImportState;

use acacia_editor_host::editor_services::EditorServices;
#[cfg(feature = "acacia-rendering3d")]
use acacia_editor_host::editor_services::fixture::install_linked_editors;
use acacia_editor_host::editor_services::fixture::services_for_session;
#[cfg(feature = "acacia-rendering3d")]
use acacia_editor_host::import_watcher::{build_import_watcher, fixture::rescan};

#[cfg(feature = "acacia-animation3d")]
pub(super) const ANIMATION_EDITOR: &str = "acacia_animation3d_editor";
#[cfg(feature = "acacia-behavior")]
pub(super) const BEHAVIOR_EDITOR: &str = "acacia_behavior_editor";
#[cfg(feature = "acacia-rendering3d")]
const RENDERING_EDITOR: &str = "acacia_rendering_editor";
#[cfg(feature = "acacia-rendering3d")]
const TEMPLATE: &str = "acacia.shader.template.unlit";

/// A project that enables `packages`, opened after the edit so its importers
/// include the graph compilers.
pub(super) fn services(project: &Path, packages: &[&str]) -> Rc<EditorServices> {
    crate::initialize_editor_registry();
    services_for_session(project_session(project, packages))
}

pub(super) fn project_session(project: &Path, packages: &[&str]) -> EditorSession {
    crate::initialize_editor_registry();
    drop(EditorSession::create_project(project, None).unwrap());
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
    let mut manifest: toml::Table = toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"].as_array_mut().unwrap();
    for package in packages {
        let package = toml::Value::from(*package);
        if !enabled.contains(&package) {
            enabled.push(package);
        }
    }
    std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
    EditorSession::open_project(project, None).unwrap().0
}

#[cfg(any(feature = "acacia-behavior", feature = "acacia-rendering3d"))]
pub(super) fn create(session: &mut EditorSession, kind: &str) -> GraphNode {
    let (result, outcome) = session.graphs_mut().create_graph_node(kind, 0.0, 0.0);
    assert!(result.is_success(), "{}", result.message);
    let id = outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|element| match element {
            GraphElementId::Node(id) => Some(id),
            _ => None,
        })
        .unwrap();
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .node(id)
        .unwrap()
        .clone()
}

#[cfg(any(feature = "acacia-behavior", feature = "acacia-rendering3d"))]
pub(super) fn port(node: &GraphNode, key: &str) -> String {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap()
        .id
        .to_string()
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn the_linked_rendering_editor_authors_shader_graphs() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("shader-project");
    let services = services(&project, &["acacia-graph"]);

    install_linked_editors(&services, &project, &[RENDERING_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        let templates = session.graphs().graph_templates();
        let shader = templates.iter().find(|template| template.key == TEMPLATE).unwrap();
        assert_eq!(shader.label, "Shader Graph");
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: TEMPLATE,
        });
        assert!(created.is_success(), "{}", created.message);
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert_eq!(snapshot.document.domain.key.as_str(), "acacia.shader");
        assert!(snapshot.source_path.ends_with("ShaderGraph.acaciadata"));
        assert_eq!(snapshot.import_state, GraphImportState::Imported);
        assert!(
            snapshot
                .diagnostics
                .iter()
                .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error)
        );
        assert!(
            session
                .graphs()
                .graph_node_create_options()
                .iter()
                .any(|option| { option.kind == "acacia.shader.node.math.add" && option.label == "Add" })
        );

        let unlit = snapshot
            .document
            .nodes
            .iter()
            .find(|node| node.kind.key.as_str() == "acacia.shader.node.output.unlit")
            .unwrap()
            .clone();
        let vec3 = create(&mut session, "acacia.shader.node.constant.vec3");
        let add = create(&mut session, "acacia.shader.node.math.add");
        let uv = create(&mut session, "acacia.shader.node.vertex_uv");
        let vec3_value = port(&vec3, "acacia.shader.port.output");
        let candidates = [
            port(&add, "acacia.shader.port.input.0"),
            port(&add, "acacia.shader.port.input.1"),
            port(&unlit, "acacia.shader.port.unlit.color"),
            port(&unlit, "acacia.shader.port.unlit.alpha"),
        ];
        assert_eq!(
            session.graphs().graph_connectable_ports(&vec3_value, &candidates),
            candidates[..2]
        );
        let (connected, _) = session.graphs_mut().connect_graph_ports(&vec3_value, &candidates[0]);
        assert!(connected.is_success(), "{}", connected.message);
        let uv_value = port(&uv, "acacia.shader.port.output");
        let (refused, _) = session.graphs_mut().connect_graph_ports(&uv_value, &candidates[3]);
        assert!(!refused.is_success());

        create(&mut session, "acacia.shader.node.output.unlit");
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert!(matches!(snapshot.import_state, GraphImportState::Failed(_)));
        assert!(snapshot.diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == DiagnosticSeverity::Error && diagnostic.code.starts_with("shader.")
        }));
    }

    install_linked_editors(&services, &project, &[]);
    assert!(services.session().borrow().graphs().graph_templates().is_empty());
    services.shutdown_with_host();
}

#[cfg(feature = "acacia-rendering3d")]
fn node_count(session: &EditorSession) -> usize {
    session.graphs().graph_snapshot().unwrap().document.nodes.len()
}

/// A folder arriving under assets makes the watcher rescan the project, and
/// that can land between an edit and its undo. Nobody asked for the rescan, so
/// the edit stays undoable.
#[cfg(feature = "acacia-rendering3d")]
#[test]
fn a_watcher_rescan_leaves_a_graph_edit_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("rescan-project");
    let services = services(&project, &["acacia-graph"]);
    install_linked_editors(&services, &project, &[RENDERING_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: TEMPLATE,
        });
        assert!(created.is_success(), "{}", created.message);
        let mut watcher = build_import_watcher(&session).unwrap();
        let nodes = node_count(&session);

        create(&mut session, "acacia.shader.node.math.add");
        assert_eq!(node_count(&session), nodes + 1);
        rescan(&mut watcher, &mut session);
        assert_eq!(node_count(&session), nodes + 1);

        let undone = session.undo();
        assert!(undone.is_success(), "{}", undone.message);
        assert_eq!(node_count(&session), nodes);

        rescan(&mut watcher, &mut session);
        let redone = session.redo();
        assert!(redone.is_success(), "{}", redone.message);
        assert_eq!(node_count(&session), nodes + 1);
        watcher.shutdown();
    }
    install_linked_editors(&services, &project, &[]);
    services.shutdown_with_host();
}
