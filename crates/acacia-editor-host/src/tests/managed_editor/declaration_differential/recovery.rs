use super::*;

#[test]
fn broken_project_extensions_leave_builtin_node_creation_available() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join("acacia.toml"),
        "[project]\nname = \"recoverable\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nbroken = { path = \"missing-plugin\", importers = false }\n",
    );
    let images = acacia_project::native_plugins::play_image::image_root(project.path());
    std::fs::create_dir_all(&images).unwrap();
    write(&images.join("current.json"), "invalid previous publication");

    let mut prepared = crate::startup::prepare_editor(project.path(), false).unwrap();
    assert!(prepared.failure.is_none());
    assert!(prepared
        .session
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| {
            entry
                .message
                .contains("Project editor extensions are unavailable")
        }));
    assert!(prepared
        .declarations
        .node_creations
        .iter()
        .any(|node| { node.id == "acacia.create.general" }));
    assert!(prepared.session.new_world(None).is_success());
    let result = create_node_from_declaration(
        &mut prepared.session,
        &prepared.declarations,
        "acacia.create.general",
    );
    assert!(result.is_success(), "{}", result.message);
    assert!(!prepared.session.snapshot().selected_node_id.is_empty());
}
