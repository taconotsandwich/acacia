use super::*;

#[test]
fn broken_project_extensions_leave_builtin_node_creation_available() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join("acacia.toml"),
        "[project]\nname = \"recoverable\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    );

    let prepared = crate::startup::prepare_editor(project.path(), false, None, &|_| {}).unwrap();
    assert!(prepared.failure.is_none());
    // Two script projects and no `entry_assembly` leave the project's editor
    // assembly unresolved, so its extensions cannot load.
    let scripts = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    for name in ["First", "Second"] {
        write(
            &scripts.join(format!("{name}.csproj")),
            "<Project Sdk=\"Acacia.Sdk\" />",
        );
    }
    let services = crate::editor_services::fixture::services_for_session(prepared.session);
    services.initialize_extensions(false, &|_| {}).unwrap();
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| { entry.message.contains("Project editor extensions are unavailable") })
    );
    assert!(
        services
            .managed_editor()
            .borrow()
            .node_creations
            .iter()
            .any(|node| { node.id == "acacia.create.general" })
    );
    assert!(services.session().borrow_mut().new_world(None).is_success());
    let result = create_node_from_declaration(
        &mut services.session().borrow_mut(),
        &services.managed_editor().borrow(),
        "acacia.create.general",
    );
    assert!(result.is_success(), "{}", result.message);
    assert!(!services.session().borrow().snapshot().selected_node_id.is_empty());
    services.shutdown_with_host();
}
