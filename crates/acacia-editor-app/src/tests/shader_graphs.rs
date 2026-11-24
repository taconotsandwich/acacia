use std::path::Path;
use std::rc::Rc;

use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::{install_linked_editors, services_for_session};
use acacia_graph_editor::session::GraphEditing;
use acacia_project::manifest::find_project_manifest;

const RENDERING_EDITOR: &str = "acacia_rendering_editor";
const UNLIT_TEMPLATE: &str = "acacia.shader.template.unlit";

fn project_services(project: &Path, packages: &[&str]) -> Rc<EditorServices> {
    crate::initialize_editor_registry();
    drop(EditorSession::create_project(project, None).unwrap());
    let manifest_path = find_project_manifest(project).unwrap();
    let mut manifest: toml::Table = toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"].as_array_mut().unwrap();
    enabled.clear();
    for package in packages {
        enabled.push(toml::Value::from(*package));
    }
    std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
    let (session, _) = EditorSession::open_project(project, None).unwrap();
    services_for_session(session)
}

fn assert_shader_graph_refused(services: &Rc<EditorServices>, project: &Path) {
    install_linked_editors(services, project, &[RENDERING_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        assert!(
            session
                .graphs()
                .graph_templates()
                .iter()
                .all(|template| template.key != UNLIT_TEMPLATE),
            "shader graph template must not register without a compiled 3D shader graph compiler"
        );
        let console = session.snapshot().console_entries;
        assert!(
            console.iter().any(|entry| {
                entry.message.contains("acacia.shader")
                    && entry
                        .message
                        .contains("no graph compiler is registered for this domain")
            }),
            "expected refusal console entry naming acacia.shader, got: {console:?}"
        );
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: UNLIT_TEMPLATE,
        });
        assert!(!created.is_success());
        assert!(
            created.message.contains(UNLIT_TEMPLATE),
            "expected refusal naming {UNLIT_TEMPLATE}, got: {}",
            created.message
        );
    }
    install_linked_editors(services, project, &[]);
    services.shutdown_with_host();
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn shipped_editor_opens_and_imports_shader_graph_and_refuses_project_without_3d() {
    use acacia_graph_editor::graph_authoring::GraphImportState;

    let temp = tempfile::tempdir().unwrap();
    let project_3d = temp.path().join("shader-graph-3d");
    let services = project_services(&project_3d, &["acacia-rendering3d", "acacia-graph"]);
    install_linked_editors(&services, &project_3d, &[RENDERING_EDITOR]);
    {
        let mut session = services.session().borrow_mut();
        assert!(
            session
                .graphs()
                .graph_templates()
                .iter()
                .any(|template| template.key == UNLIT_TEMPLATE),
            "expected shader graph template with acacia-rendering3d enabled"
        );
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: UNLIT_TEMPLATE,
        });
        assert!(created.is_success(), "{}", created.message);
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert_eq!(snapshot.document.domain.key.as_str(), "acacia.shader");
        assert_eq!(snapshot.import_state, GraphImportState::Imported);
        let asset_id = snapshot.asset_id.to_string();
        assert!(
            session
                .snapshot()
                .assets
                .iter()
                .any(|entry| entry.path.ends_with("#graph/material.acaciadata")),
            "expected imported shader graph material subasset"
        );

        let closed = session.graphs_mut().close_graph_asset();
        assert!(closed.is_success(), "{}", closed.message);
        let reopened = session.graphs_mut().open_graph_asset(&asset_id);
        assert!(reopened.is_success(), "{}", reopened.message);
        let reopened_snapshot = session.graphs().graph_snapshot().unwrap();
        assert_eq!(reopened_snapshot.import_state, GraphImportState::Imported);
    }
    install_linked_editors(&services, &project_3d, &[]);
    services.shutdown_with_host();

    let project_no_3d = temp.path().join("shader-graph-no-3d");
    let services = project_services(&project_no_3d, &["acacia-rendering", "acacia-graph"]);
    assert_shader_graph_refused(&services, &project_no_3d);
}

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
#[test]
fn shipped_editor_without_3d_package_refuses_shader_graph_without_panic() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("shader-graph-no-3d-build");
    let services = project_services(&project, &["acacia-rendering", "acacia-graph"]);
    assert_shader_graph_refused(&services, &project);
}
