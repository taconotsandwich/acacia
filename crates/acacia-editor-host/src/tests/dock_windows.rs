use super::*;
use acacia_editor::panels::INSPECTOR;

#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
#[path = "dock_windows/managed.rs"]
mod managed;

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
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message == "window unavailable" && entry.source == "dock")
    );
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

fn extension_dock(floating: bool) -> DockState {
    let mut dock = DockState::new();
    dock.set_managed_panels(vec![
        acacia_editor::dock::controller::ManagedPanelDescriptor {
            id: "extension".into(),
            title: "Extension".into(),
            closable: true,
            role: acacia_editor::panels::PanelRole::Tool,
            default_region: acacia_editor::dock::registry::Region::Bottom,
            default_floating: floating,
        },
    ]);
    dock
}

#[test]
fn initial_mount_opens_restored_extensions_once() {
    let mut dock = extension_dock(true);
    dock.toggle_panel("extension");
    let initial = DockSnapshot::default().effects(&dock);
    assert_eq!(initial.open_extensions, vec!["extension"]);
    assert_eq!(initial.create_windows, vec!["extension"]);
    assert!(initial.close_extensions.is_empty());
    assert_eq!(
        DockSnapshot::capture(&dock).effects(&dock),
        DockEffects::default()
    );
}

#[test]
fn extension_lifecycle_follows_mount_changes_across_toggle_float_and_reset() {
    let mut dock = extension_dock(false);
    let before = DockSnapshot::capture(&dock);
    dock.toggle_panel("extension");
    assert_eq!(before.effects(&dock).open_extensions, vec!["extension"]);
    let before = DockSnapshot::capture(&dock);
    assert!(dock.float_panel("extension"));
    let floated = before.effects(&dock);
    assert_eq!(floated.create_windows, vec!["extension"]);
    assert!(floated.close_extensions.is_empty() && floated.open_extensions.is_empty());
    let before = DockSnapshot::capture(&dock);
    dock.close_floating_window("extension");
    let docked = before.effects(&dock);
    assert_eq!(docked.close_windows, vec!["extension"]);
    assert!(docked.close_extensions.is_empty() && docked.open_extensions.is_empty());
    assert_eq!(
        docked.reset_input,
        vec![
            acacia_editor::dock::controller::DockWindow::Main,
            acacia_editor::dock::controller::DockWindow::Floating("extension".into())
        ]
    );
    let before = DockSnapshot::capture(&dock);
    dock.reset();
    assert_eq!(before.effects(&dock).close_extensions, vec!["extension"]);
}

#[test]
fn closing_a_window_only_extension_releases_its_mount_and_native_window() {
    let mut dock = extension_dock(true);
    dock.toggle_panel("extension");
    let before = DockSnapshot::capture(&dock);
    dock.close_floating_window("extension");
    let closed = before.effects(&dock);
    assert_eq!(closed.close_extensions, vec!["extension"]);
    assert_eq!(closed.close_windows, vec!["extension"]);
    assert!(closed.create_windows.is_empty());
    assert!(!dock.is_panel_mounted("extension"));
    let before = DockSnapshot::capture(&dock);
    dock.close_floating_window("extension");
    assert_eq!(before.effects(&dock), DockEffects::default());
}
