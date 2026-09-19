use super::*;

#[test]
fn recovery_has_no_project_declarations_or_project_worker() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let mut prepared = prepare_editor(&missing, false).unwrap();
    assert!(prepared.failure.as_ref().unwrap().contains("missing"));
    assert!(prepared.session.project_path().is_empty());
    assert!(!prepared.session.has_world());
    assert!(prepared.declarations.inspector_editors.is_empty());
    assert!(crate::import_watcher::build_import_watcher(&prepared.session).is_none());
    let mut dock = acacia_editor::dock::controller::DockState::new();
    initialize_dock(&mut prepared.session, &mut dock);
    assert!(!missing.exists());
    assert!(prepared
        .session
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.contains("Startup project failed")));
}

#[test]
fn strict_startup_returns_failure_instead_of_recovery() {
    let temp = tempfile::tempdir().unwrap();
    assert!(prepare_editor(&temp.path().join("missing"), true).is_err());
}

#[test]
fn malformed_project_recovers_without_loading_its_extensions() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "invalid [").unwrap();
    let prepared = prepare_editor(project.path(), false).unwrap();
    assert!(prepared.failure.is_some());
    assert!(prepared.session.project_path().is_empty());
    assert!(prepared.declarations.windows.is_empty());
}
