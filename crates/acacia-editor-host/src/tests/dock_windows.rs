use super::*;
use acacia_editor::panels::INSPECTOR;

#[test]
fn failed_window_creation_restores_and_persists_the_panel() {
    let temp = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(temp.path().join("user"));
    let project = temp.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let mut dock = DockState::with_paths(paths.clone());
    dock.bind_project(project.clone()).unwrap();
    let mut session = EditorSession::new();
    assert!(dock.float_panel(INSPECTOR));
    complete_floating_window(
        &mut dock,
        &mut session,
        INSPECTOR,
        Err("window unavailable".into()),
    );
    assert!(!dock.is_floating(INSPECTOR));
    assert!(dock.is_panel_mounted(INSPECTOR));
    assert!(session
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message == "window unavailable" && entry.source == "dock"));
    let mut restored = DockState::with_paths(paths);
    restored.bind_project(project).unwrap();
    assert!(restored.is_panel_mounted(INSPECTOR));
    assert!(!restored.is_floating(INSPECTOR));
}

#[test]
fn failed_extension_window_is_closed_and_can_be_opened_again() {
    let mut dock = DockState::new();
    dock.set_managed_panels(vec![
        acacia_editor::dock::controller::ManagedPanelDescriptor {
            id: "extension".into(),
            title: "Extension".into(),
            closable: true,
            role: acacia_editor::panels::PanelRole::Tool,
            default_region: acacia_editor::dock::registry::Region::Bottom,
            default_floating: true,
        },
    ]);
    let mut session = EditorSession::new();
    dock.toggle_panel("extension");
    assert!(dock.is_floating("extension"));
    complete_floating_window(
        &mut dock,
        &mut session,
        "extension",
        Err("creation failed".into()),
    );
    assert!(!dock.is_panel_mounted("extension"));
    dock.toggle_panel("extension");
    assert!(dock.is_floating("extension"));
}
