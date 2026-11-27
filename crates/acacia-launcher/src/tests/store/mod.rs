use acacia_core::GraphicsBackendPreference;

use super::*;
use crate::test_support::exited_pid;

#[test]
fn store_creates_split_settings_and_state_with_default_project_root() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("user"));
    let config = store.load_config().unwrap();

    assert_eq!(config.project_root, default_project_root());
    assert!(store.settings_path().exists());
    assert!(store.state_path().exists());
    assert!(store.logs_dir().is_dir());
    assert!(store.cache_dir().is_dir());
}

#[test]
fn launcher_settings_and_state_use_explicit_snake_case_schema_names() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.project_root = temp.path().join("projects");
    config.known_projects.push(ProjectRecord {
        path: temp.path().join("known"),
        last_opened_unix: Some(7),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running"),
        pid: 42,
    });

    store.save_config(&config).unwrap();
    let settings = fs::read_to_string(store.settings_path()).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();

    assert!(settings.contains("project_root"));
    assert!(!settings.contains("known_projects"));
    assert!(state.contains("known_projects"));
    assert!(state.contains("last_opened_unix"));
    assert!(state.contains("active_sessions"));
    assert!(state.contains("project_path"));
    assert!(!state.contains("project_root"));
}

#[test]
fn the_graphics_backend_choice_persists_in_the_settings_and_defaults_to_native() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    assert_eq!(
        store.load_config().unwrap().graphics_backend,
        GraphicsBackendPreference::Native
    );

    // Settings written before the choice existed still load.
    let root = temp.path().join("projects");
    fs::write(store.settings_path(), format!("project_root = '{}'\n", root.display())).unwrap();
    let mut config = store.load_config().unwrap();
    assert_eq!(config.project_root, root);
    assert_eq!(config.graphics_backend, GraphicsBackendPreference::Native);

    config.graphics_backend = GraphicsBackendPreference::Wgpu;
    store.save_config(&config).unwrap();
    let settings = fs::read_to_string(store.settings_path()).unwrap();
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(settings.contains("graphics_backend = \"wgpu\""));
    assert!(!state.contains("graphics_backend"));
    assert_eq!(
        store.load_config().unwrap().graphics_backend,
        GraphicsBackendPreference::Wgpu
    );
}

#[test]
fn load_config_prunes_and_persists_sessions_whose_editor_exited() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    store.save_config(&config).unwrap();

    let reloaded = store.load_config().unwrap();

    assert_eq!(reloaded.active_sessions.len(), 1);
    assert_eq!(reloaded.active_sessions[0].pid, std::process::id());
    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
#[ignore = "moves a temporary directory to the operating system Trash"]
fn system_trash_moves_directory_to_os_trash() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("trash-check");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("marker.txt"), "trash").unwrap();

    SystemTrash.move_to_trash(&project).unwrap();

    assert!(!project.exists());
}
