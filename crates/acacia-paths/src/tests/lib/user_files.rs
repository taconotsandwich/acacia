//! The files `AcaciaPaths` names under an explicit root. These stay apart
//! from the discovery tests: acacia-editor's
//! `only_the_editor_startup_reaches_the_user_recents_file` refuses any source
//! that both discovers the user's folders and names the recents file.

use std::path::PathBuf;

use crate::AcaciaPaths;

#[test]
fn explicit_root_partitions_settings_state_data_cache_and_logs() {
    let paths = AcaciaPaths::from_root("/tmp/acacia-user-root");

    assert_eq!(
        paths.launcher_settings_file(),
        PathBuf::from("/tmp/acacia-user-root/settings/launcher.toml")
    );
    assert_eq!(
        paths.launcher_state_file(),
        PathBuf::from("/tmp/acacia-user-root/state/launcher.toml")
    );
    assert_eq!(
        paths.launcher_cache_dir(),
        PathBuf::from("/tmp/acacia-user-root/cache/launcher")
    );
    assert_eq!(
        paths.launcher_logs_dir(),
        PathBuf::from("/tmp/acacia-user-root/logs/launcher")
    );
    assert_eq!(
        paths.templates_dir(),
        PathBuf::from("/tmp/acacia-user-root/data/templates")
    );
    assert_eq!(
        paths.native_build_cache_dir(),
        PathBuf::from("/tmp/acacia-user-root/cache/native-builds")
    );
    assert_eq!(
        paths.editor_recents_file(),
        PathBuf::from("/tmp/acacia-user-root/state/editor/recent-projects.toml")
    );
}

#[test]
fn dock_layout_is_outside_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let user_root = temp.path().join("user");
    std::fs::create_dir(&project).unwrap();
    let paths = AcaciaPaths::from_root(&user_root);

    let layout = paths.dock_layout_file(&project);

    assert!(layout.starts_with(user_root.join("state/projects")));
    assert!(!layout.starts_with(project));
}

#[test]
fn per_project_user_files_are_outside_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let user_root = temp.path().join("user");
    std::fs::create_dir(&project).unwrap();
    let paths = AcaciaPaths::from_root(&user_root);

    let settings = paths.project_settings_dir(&project);
    let overrides = paths.package_overrides_file(&project);
    let state = paths.project_state_dir(&project);

    assert!(overrides.starts_with(user_root.join("settings/projects")));
    assert!(state.starts_with(user_root.join("state/projects")));
    assert!(!overrides.starts_with(&project));
    assert!(!state.starts_with(&project));
    assert!(settings.starts_with(user_root.join("settings/projects")));
    assert!(!settings.starts_with(&project));
    assert_eq!(overrides.parent(), Some(settings.as_path()));
}
