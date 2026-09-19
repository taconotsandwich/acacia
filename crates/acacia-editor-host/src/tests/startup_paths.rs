use super::*;

#[test]
fn startup_project_path_uses_positional_arg_before_env() {
    let resolved = startup_project_path_from(
        [std::ffi::OsString::from("/from/arg")],
        Some(std::ffi::OsString::from("/from/env")),
        || PathBuf::from("/fallback"),
    );

    assert_eq!(resolved, PathBuf::from("/from/arg"));
}

#[test]
fn startup_project_path_uses_env_when_no_positional_arg() {
    let resolved =
        startup_project_path_from([], Some(std::ffi::OsString::from("/from/env")), || {
            PathBuf::from("/fallback")
        });

    assert_eq!(resolved, PathBuf::from("/from/env"));
}

#[test]
fn startup_project_path_ignores_dash_prefixed_launch_args() {
    let resolved = startup_project_path_from(
        [std::ffi::OsString::from("-psn_0_123")],
        Some(std::ffi::OsString::from("/from/env")),
        || PathBuf::from("/fallback"),
    );

    assert_eq!(resolved, PathBuf::from("/from/env"));
}

#[test]
fn packaged_default_resolves_from_macos_app_executable() {
    let workspace_default = Path::new("/workspace/samples/sample-3d-minimal");
    let executable = Path::new("/Applications/Acacia.app/Contents/MacOS/acacia-editor-shell");

    assert_eq!(
        resolve_default_project_path(Some(executable), None, workspace_default, |_| true),
        PathBuf::from("/Applications/Acacia.app/Contents/Resources/samples/sample-3d-minimal")
    );
}

#[test]
fn packaged_default_resolves_from_outer_app_for_helper_executable() {
    let workspace_default = Path::new("/workspace/samples/sample-3d-minimal");
    let executable = Path::new(
        "/Applications/Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-shell",
    );

    assert_eq!(
        resolve_default_project_path(Some(executable), None, workspace_default, |_| true),
        PathBuf::from("/Applications/Acacia.app/Contents/Resources/samples/sample-3d-minimal")
    );
}

#[test]
fn packaged_default_resolves_from_linux_bin_executable() {
    let workspace_default = Path::new("/workspace/samples/sample-3d-minimal");
    let executable = Path::new("/opt/acacia/bin/acacia-editor-shell");

    assert_eq!(
        resolve_default_project_path(Some(executable), None, workspace_default, |_| true),
        PathBuf::from("/opt/acacia/resources/samples/sample-3d-minimal")
    );
}

#[test]
fn packaged_default_uses_canonical_executable_for_install_symlink() {
    let workspace_default = Path::new("/workspace/samples/sample-3d-minimal");
    let install_symlink = Path::new("/usr/local/bin/acacia-editor-shell");
    let canonical_executable = Path::new("/usr/local/share/acacia/bin/acacia-editor-shell");
    let canonical_project =
        PathBuf::from("/usr/local/share/acacia/resources/samples/sample-3d-minimal");

    assert_eq!(
        resolve_default_project_path(
            Some(install_symlink),
            Some(canonical_executable),
            workspace_default,
            |candidate| candidate == canonical_project,
        ),
        canonical_project
    );
}

#[cfg(unix)]
#[test]
fn packaged_default_follows_an_install_profile_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let installed_root = temp.path().join("share/acacia");
    let installed_executable = installed_root.join("bin/acacia-editor-shell");
    let installed_project = installed_root.join("resources/samples/sample-3d-minimal");
    std::fs::create_dir_all(installed_executable.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&installed_project).unwrap();
    std::fs::write(&installed_executable, b"editor").unwrap();
    let installed_project = installed_project.canonicalize().unwrap();

    let convenience_executable = temp.path().join("bin/acacia-editor-shell");
    std::fs::create_dir_all(convenience_executable.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&installed_executable, &convenience_executable).unwrap();

    assert_eq!(
        resolve_default_project_path_from_executable(
            Some(&convenience_executable),
            Path::new("/workspace/samples/sample-3d-minimal"),
        ),
        installed_project
    );
}

#[test]
fn development_default_falls_back_to_workspace_sample() {
    let workspace_default = Path::new("/workspace/samples/sample-3d-minimal");
    let executable = Path::new("/workspace/target/debug/acacia-editor-shell");

    assert_eq!(
        resolve_default_project_path(Some(executable), None, workspace_default, |_| false),
        workspace_default
    );
}
