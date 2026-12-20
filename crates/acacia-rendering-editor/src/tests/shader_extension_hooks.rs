use acacia_editor::session::EditorSession;
use acacia_editor_host::editor_services::fixture::{install_linked_editors, services_for_session};
use acacia_graph_editor::session::GraphEditing;

#[test]
fn executable_graph_schemas_follow_extension_install_reload_and_shutdown() {
    crate::initialize_editor_registry();

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"graph-extensions\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let services = services_for_session(EditorSession::new());
    let has_shader = || {
        services
            .session()
            .borrow()
            .graphs()
            .graph_templates()
            .iter()
            .any(|template| template.key == "acacia.shader.template.unlit")
    };
    assert!(!has_shader());
    install_linked_editors(&services, project.path(), &["acacia_rendering_editor"]);
    assert!(has_shader());
    install_linked_editors(&services, project.path(), &["acacia_rendering_editor"]);
    assert!(has_shader());
    install_linked_editors(&services, project.path(), &[]);
    assert!(!has_shader());
    install_linked_editors(&services, project.path(), &["acacia_rendering_editor"]);
    assert!(has_shader());
    services.shutdown_with_host();
    assert!(!has_shader());
}
