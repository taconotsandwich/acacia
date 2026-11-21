use super::*;
use crate::bundle::{
    macos_contents_dir_from_executable, outer_macos_contents_dir_from_helper_executable,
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
        "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-app",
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
        "/home/u/.local/share/acacia/dev-bundles/editor/payload/Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/acacia-editor-app",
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
    assert_eq!(
        paths.native_build_cache_dir(),
        PathBuf::from("/tmp/acacia-user-root/cache/native-builds")
    );
}

#[test]
fn portable_discovery_keeps_every_directory_below_the_explicit_root() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("portable Acacia");
    let paths = AcaciaPaths::discover_with_root(Some(&root)).unwrap();
    assert_eq!(paths, AcaciaPaths::from_root(&root));
    for path in [
        paths.settings_dir(),
        paths.state_dir(),
        paths.data_dir(),
        paths.cache_dir(),
        paths.logs_dir(),
        &paths.native_build_cache_dir(),
    ] {
        assert!(path.starts_with(&root), "{}", path.display());
    }
}

#[test]
fn invalid_portable_roots_do_not_fall_back_to_platform_directories() {
    for root in ["", "relative", "../outside"] {
        assert!(matches!(
            AcaciaPaths::discover_with_root(Some(Path::new(root))),
            Err(AcaciaPathError::InvalidPortableRoot(path)) if path == Path::new(root)
        ));
    }
}

#[test]
fn discovery_reads_the_portable_root_from_the_child_environment() {
    const CHILD: &str = "ACACIA_PATHS_HOME_FIXTURE";
    if std::env::var_os(CHILD).is_some() {
        let root = PathBuf::from(std::env::var_os("ACACIA_HOME").unwrap());
        assert_eq!(
            AcaciaPaths::discover().unwrap(),
            AcaciaPaths::from_root(root)
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::discovery_reads_the_portable_root_from_the_child_environment",
        ])
        .env(CHILD, "1")
        .env("ACACIA_HOME", directory.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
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

/// The three machine-local roots are siblings under one ignorable directory,
/// and each is distinct: a binding descriptor published into the cache would be
/// deleted by `dotnet clean`, and one published into the project root would not
/// be ignored at all.
#[test]
fn machine_local_roots_are_distinct_siblings() {
    let project_root = Path::new("/projects/hero");

    assert_eq!(
        project_bindings_dir(project_root),
        Path::new("/projects/hero/caches/bindings")
    );
    assert_eq!(
        project_cache_dir(project_root),
        Path::new("/projects/hero/caches/builds")
    );
    assert_eq!(
        project_packages_dir(project_root),
        Path::new("/projects/hero/caches/packages")
    );
    assert_ne!(
        project_bindings_dir(project_root),
        project_cache_dir(project_root)
    );
}
