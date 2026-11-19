//! The acacia-graph package's editor, linked into the editor like any
//! package editor: the Shader Graph schema reaches the session through the
//! extension load, and its connection rule and validation run in its code.

use std::{path::Path, rc::Rc};

use acacia_editor::graph_authoring::GraphImportState;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_graph::{DiagnosticSeverity, GraphElementId, GraphNode};

use super::EditorServices;
use crate::import_watcher::build_import_watcher;

extern crate acacia_graph_editor;

pub(super) const GRAPH_EDITOR: &str = "acacia_graph_editor";
const TEMPLATE: &str = "acacia.shader.template.unlit";

/// A project that enables `packages`, opened after the edit so its importers
/// include the graph compilers.
pub(super) fn services(project: &Path, packages: &[&str]) -> Rc<EditorServices> {
    crate::startup::tests::services_for_session(project_session(project, packages))
}

/// The session of the project [`services`] serves.
pub(super) fn project_session(project: &Path, packages: &[&str]) -> EditorSession {
    drop(EditorSession::create_project(project, None).unwrap());
    let manifest_path = project.join("acacia.toml");
    let mut manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    for package in packages {
        let package = toml::Value::from(*package);
        if !enabled.contains(&package) {
            enabled.push(package);
        }
    }
    std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
    EditorSession::open_project(project).unwrap().0
}

pub(super) fn install(services: &Rc<EditorServices>, project: &Path, linked: &[&str]) {
    let linked = crate::managed_editor::LinkedDeclarations::of(
        services.linked_editor.as_deref().unwrap(),
        linked.iter().map(|name| (*name).to_owned()).collect(),
    )
    .unwrap();
    let _host = services.extension_scope();
    let loaded = crate::managed_editor::load_project_startup_declarations(
        project,
        None,
        None,
        None,
        &linked,
        &|| services.retire_rust_editor_for_reload(),
        &crate::managed_editor::NativeLibraries::new,
    )
    .unwrap();
    services.install_extensions(loaded).unwrap();
}

pub(super) fn create(session: &mut EditorSession, kind: &str) -> GraphNode {
    let (result, outcome) = session.create_graph_node(kind, 0.0, 0.0);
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
        .graph_snapshot()
        .unwrap()
        .document
        .node(id)
        .unwrap()
        .clone()
}

pub(super) fn port(node: &GraphNode, key: &str) -> String {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap()
        .id
        .to_string()
}

#[test]
fn the_linked_graph_editor_authors_shader_graphs() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("shader-project");
    let services = services(&project, &["acacia-graph"]);

    install(&services, &project, &[GRAPH_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        let templates = session.graph_templates();
        let shader = templates
            .iter()
            .find(|template| template.key == TEMPLATE)
            .unwrap();
        assert_eq!(shader.label, "Shader Graph");
        let created = session.create_and_select_asset(AssetCreation::Graph(TEMPLATE));
        assert!(created.is_success(), "{}", created.message);
        let snapshot = session.graph_snapshot().unwrap();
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
                .graph_node_create_options()
                .iter()
                .any(|option| { option.kind == "acacia.shader.node.add" && option.label == "Add" })
        );

        let unlit = snapshot
            .document
            .nodes
            .iter()
            .find(|node| node.kind.key.as_str() == "acacia.shader.node.output.unlit")
            .unwrap()
            .clone();
        let vec3 = create(&mut session, "acacia.shader.node.constant.vec3");
        let add = create(&mut session, "acacia.shader.node.add");
        let uv = create(&mut session, "acacia.shader.node.vertex_uv");
        let vec3_value = port(&vec3, "acacia.shader.port.constant.vec3.value");
        let candidates = [
            port(&add, "acacia.shader.port.arithmetic.a"),
            port(&add, "acacia.shader.port.arithmetic.b"),
            port(&unlit, "acacia.shader.port.unlit.color"),
            port(&unlit, "acacia.shader.port.unlit.alpha"),
        ];
        assert_eq!(
            session.graph_connectable_ports(&vec3_value, &candidates),
            candidates[..2]
        );
        let (connected, _) = session.connect_graph_ports(&vec3_value, &candidates[0]);
        assert!(connected.is_success(), "{}", connected.message);
        let uv_value = port(&uv, "acacia.shader.port.vertex_uv.value");
        let (refused, _) = session.connect_graph_ports(&uv_value, &candidates[3]);
        assert!(!refused.is_success());

        create(&mut session, "acacia.shader.node.output.unlit");
        let snapshot = session.graph_snapshot().unwrap();
        assert!(matches!(snapshot.import_state, GraphImportState::Failed(_)));
        assert!(snapshot.diagnostics.iter().any(|diagnostic| {
            diagnostic.severity == DiagnosticSeverity::Error
                && diagnostic.code.starts_with("shader.")
        }));
    }

    install(&services, &project, &[]);
    assert!(services.session().borrow().graph_templates().is_empty());
    services.shutdown_with_host();
}

fn node_count(session: &EditorSession) -> usize {
    session.graph_snapshot().unwrap().document.nodes.len()
}

/// A folder arriving under assets makes the watcher rescan the project, and
/// that can land between an edit and its undo. Nobody asked for the rescan, so
/// the edit stays undoable.
#[test]
fn a_watcher_rescan_leaves_a_graph_edit_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("rescan-project");
    let services = services(&project, &["acacia-graph"]);
    install(&services, &project, &[GRAPH_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        let created = session.create_and_select_asset(AssetCreation::Graph(TEMPLATE));
        assert!(created.is_success(), "{}", created.message);
        let mut watcher = build_import_watcher(&session).unwrap();
        let nodes = node_count(&session);

        create(&mut session, "acacia.shader.node.add");
        assert_eq!(node_count(&session), nodes + 1);
        watcher.run_test_rescan(&mut session);
        assert_eq!(node_count(&session), nodes + 1);

        let undone = session.undo();
        assert!(undone.is_success(), "{}", undone.message);
        assert_eq!(node_count(&session), nodes);

        watcher.run_test_rescan(&mut session);
        let redone = session.redo();
        assert!(redone.is_success(), "{}", redone.message);
        assert_eq!(node_count(&session), nodes + 1);
        watcher.shutdown();
    }
    install(&services, &project, &[]);
    services.shutdown_with_host();
}
