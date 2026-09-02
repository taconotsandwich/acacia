use super::*;
use crate::bundle::{
    bundled_macos_contents_dir_from_executable, macos_contents_dir_from_executable,
    outer_macos_contents_dir_from_helper_executable,
};

#[test]
fn macos_contents_dir_recognizes_flat_app_executable() {
    let executable = Path::new("/X/Foo.app/Contents/MacOS/bin");

    assert_eq!(
        macos_contents_dir_from_executable(executable),
        Some(Path::new("/X/Foo.app/Contents"))
    );
}

#[test]
fn outer_macos_contents_dir_recognizes_nested_helper_executable() {
    let executable = Path::new(
        "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-shell",
    );

    assert_eq!(
        outer_macos_contents_dir_from_helper_executable(executable),
        Some(Path::new("/Applications/Acacia.app/Contents"))
    );
}

#[test]
fn outer_macos_contents_dir_recognizes_an_installed_bundle_root() {
    // An installed development bundle stages the same tree under a directory
    // named `payload`, which carries no `.app` extension.
    let executable = Path::new(
        "/home/u/.local/share/acacia/dev-bundles/editor/payload/Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-editor-shell",
    );

    assert_eq!(
        outer_macos_contents_dir_from_helper_executable(executable),
        Some(Path::new(
            "/home/u/.local/share/acacia/dev-bundles/editor/payload/Contents"
        ))
    );
}

#[test]
fn macos_bundle_helpers_reject_non_bundle_executable() {
    let executable = Path::new("/usr/local/bin/acacia");

    assert_eq!(macos_contents_dir_from_executable(executable), None);
    assert_eq!(
        outer_macos_contents_dir_from_helper_executable(executable),
        None
    );
    assert_eq!(bundled_macos_contents_dir_from_executable(executable), None);
}

#[test]
fn bundled_macos_contents_dir_prefers_outer_bundle_and_falls_back_to_flat_bundle() {
    let helper_executable = Path::new(
        "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-shell",
    );
    let flat_executable = Path::new("/X/Foo.app/Contents/MacOS/bin");

    assert_eq!(
        bundled_macos_contents_dir_from_executable(helper_executable),
        Some(Path::new("/Applications/Acacia.app/Contents"))
    );
    assert_eq!(
        bundled_macos_contents_dir_from_executable(flat_executable),
        Some(Path::new("/X/Foo.app/Contents"))
    );
}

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
}

#[test]
fn canonical_project_paths_share_one_state_key() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir(&project).unwrap();

    assert_eq!(
        project_path_key(&project),
        project_path_key(&project.join("."))
    );
}

#[test]
fn different_projects_have_different_state_keys() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();

    assert_ne!(project_path_key(&first), project_path_key(&second));
}

#[cfg(unix)]
#[test]
fn distinct_non_utf_project_paths_have_different_state_keys() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let first = PathBuf::from(OsString::from_vec(b"/tmp/acacia-project-\x80".to_vec()));
    let second = PathBuf::from(OsString::from_vec(b"/tmp/acacia-project-\x81".to_vec()));

    assert_ne!(project_path_key(&first), project_path_key(&second));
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

    let overrides = paths.package_overrides_file(&project);
    let play_data = paths.editor_play_user_data_dir(&project);

    assert!(overrides.starts_with(user_root.join("settings/projects")));
    assert!(play_data.starts_with(user_root.join("state/projects")));
    assert!(!overrides.starts_with(&project));
    assert!(!play_data.starts_with(&project));
}

/// The three machine-local roots are siblings under one ignorable directory,
/// and each is distinct: a binding descriptor published into the cache would be
/// deleted by `dotnet clean`, and one published into the project root would not
/// be ignored at all.
#[test]
fn machine_local_roots_are_distinct_siblings() {
    let project_root = Path::new("/projects/hero");

    assert_eq!(
        project_bindings_dir(project_root),
        Path::new("/projects/hero/.acacia/bindings")
    );
    assert_eq!(
        project_cache_dir(project_root),
        Path::new("/projects/hero/.acacia/cache")
    );
    assert_eq!(
        project_packages_dir(project_root),
        Path::new("/projects/hero/.acacia/packages")
    );
    assert_ne!(
        project_bindings_dir(project_root),
        project_cache_dir(project_root)
    );
}
