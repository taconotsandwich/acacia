use super::*;

use acacia_paths::install::{Bundle, Tool, INSTALL_IDENTITY_FILE};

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

fn installed(bundle: Bundle) -> Bundle {
    std::fs::create_dir_all(bundle.resources_dir()).unwrap();
    std::fs::write(bundle.resources_dir().join(INSTALL_IDENTITY_FILE), b"{}").unwrap();
    bundle
}

const WORKSPACE_DEFAULT: &str = "/workspace/samples/sample-3d-minimal";

#[test]
fn an_installed_editor_opens_the_sample_its_bundle_ships() {
    let temp = tempfile::tempdir().unwrap();
    for bundle in [
        installed(Bundle::macos(temp.path().join("acacia.app/Contents"))),
        installed(Bundle::prefix(temp.path().join("acacia-ubuntu"))),
    ] {
        assert_eq!(
            resolve_default_project_path_from_executable(
                Some(&bundle.tool(Tool::Editor)),
                Path::new(WORKSPACE_DEFAULT),
            ),
            bundle.resources_dir().join("samples/sample-3d-minimal")
        );
    }
}

#[test]
fn a_renamed_editor_helper_opens_the_outer_bundle_sample() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::macos(temp.path().join("Acacia.app/Contents")));
    let helper = temp.path().join(
        "Acacia.app/Contents/Library/Helpers/Renamed Editor.app/Contents/MacOS/acacia-editor-app",
    );

    assert_eq!(
        resolve_default_project_path_from_executable(Some(&helper), Path::new(WORKSPACE_DEFAULT)),
        bundle.resources_dir().join("samples/sample-3d-minimal")
    );
}

#[cfg(unix)]
#[test]
fn packaged_default_follows_an_install_profile_symlink() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = installed(Bundle::prefix(temp.path().join("share/acacia")));
    let installed_executable = bundle.tool(Tool::Editor);
    std::fs::create_dir_all(installed_executable.parent().unwrap()).unwrap();
    std::fs::write(&installed_executable, b"editor").unwrap();

    let convenience_executable = temp.path().join("links/acacia-editor-app");
    std::fs::create_dir_all(convenience_executable.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&installed_executable, &convenience_executable).unwrap();

    let bundle = Bundle::prefix(temp.path().join("share/acacia").canonicalize().unwrap());
    assert_eq!(
        resolve_default_project_path_from_executable(
            Some(&convenience_executable),
            Path::new(WORKSPACE_DEFAULT),
        ),
        bundle.resources_dir().join("samples/sample-3d-minimal")
    );
}

#[test]
fn a_cargo_built_editor_opens_the_workspace_sample() {
    let temp = tempfile::tempdir().unwrap();
    for executable in [
        temp.path().join("target/debug/acacia-editor-app"),
        temp.path().join("bin/acacia-editor-app"),
    ] {
        assert_eq!(
            resolve_default_project_path_from_executable(
                Some(&executable),
                Path::new(WORKSPACE_DEFAULT),
            ),
            PathBuf::from(WORKSPACE_DEFAULT)
        );
    }
}
