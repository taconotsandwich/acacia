use super::*;
use crate::bundle::{macos_contents_dir_from_executable, outer_macos_contents_dir_from_helper_executable};

mod user_files;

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
    assert_eq!(outer_macos_contents_dir_from_helper_executable(executable), None);
}

#[test]
fn portable_discovery_keeps_every_directory_below_the_explicit_root() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("portable Acacia");
    let paths = AcaciaPaths::discover_with(Some(&root), None).unwrap();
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
            AcaciaPaths::discover_with(Some(Path::new(root)), None),
            Err(AcaciaPathError::InvalidPortableRoot(path)) if path == Path::new(root)
        ));
    }
}

#[test]
fn an_installed_engine_keeps_its_caches_in_the_folder_its_installer_made() {
    let directory = tempfile::tempdir().unwrap();
    let bundle = install::Bundle::prefix(directory.path().join("application"));
    let cache = bundle.cache_dir().unwrap();
    let installed = install::InstallLayout::Bundle(bundle);
    let platform = AcaciaPaths::discover_with(None, None).unwrap();

    assert_eq!(AcaciaPaths::discover_with(None, Some(&installed)).unwrap(), platform);

    std::fs::create_dir(&cache).unwrap();
    let paths = AcaciaPaths::discover_with(None, Some(&installed)).unwrap();
    assert_eq!(paths.cache_dir(), cache);
    assert!(paths.native_build_cache_dir().starts_with(&cache));
    assert_eq!(paths.settings_dir(), platform.settings_dir());
    assert_eq!(paths.data_dir(), platform.data_dir());
    assert_eq!(paths.state_dir(), platform.state_dir());

    let portable = directory.path().join("portable");
    assert_eq!(
        AcaciaPaths::discover_with(Some(&portable), Some(&installed)).unwrap(),
        AcaciaPaths::from_root(&portable)
    );
}

#[test]
fn discovery_reads_the_portable_root_from_the_child_environment() {
    const CHILD: &str = "ACACIA_PATHS_HOME_FIXTURE";
    if std::env::var_os(CHILD).is_some() {
        let root = PathBuf::from(std::env::var_os("ACACIA_HOME").unwrap());
        assert_eq!(AcaciaPaths::discover().unwrap(), AcaciaPaths::from_root(root));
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

/// The child starts two directories below a member manifest without
/// `[workspace]`, which sits below the manifest that declares it. The root is
/// compared in its canonical form: on Windows the current directory never
/// carries the `\\?\` prefix that canonicalizing the fixture adds.
#[test]
fn the_workspace_root_is_the_nearest_ancestor_declaring_a_workspace() {
    const CHILD: &str = "ACACIA_PATHS_WORKSPACE_FIXTURE";
    if let Some(root) = std::env::var_os(CHILD) {
        assert_eq!(
            find_workspace_root()
                .expect("workspace root should resolve")
                .canonicalize()
                .unwrap(),
            PathBuf::from(root)
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let member = root.join("crates/member");
    let start = member.join("src/deep");
    std::fs::create_dir_all(&start).unwrap();
    std::fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/member\"]\n").unwrap();
    std::fs::write(member.join("Cargo.toml"), "[package]\nname = \"member\"\n").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::the_workspace_root_is_the_nearest_ancestor_declaring_a_workspace",
        ])
        .current_dir(&start)
        .env(CHILD, &root)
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

    assert_eq!(project_path_key(&project), project_path_key(&project.join(".")));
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

/// The machine-local roots are siblings under one ignorable directory, and
/// each is distinct: a binding descriptor or shader cache entry published into
/// the build cache would be deleted by `dotnet clean`, and one published into
/// the project root would not be ignored at all.
#[test]
fn machine_local_roots_are_distinct_siblings() {
    let project_root = Path::new("/projects/hero");

    assert_eq!(PROJECT_SHADERS_DIR, "shaders");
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
    assert_eq!(
        project_shaders_dir(project_root),
        Path::new("/projects/hero/caches/shaders")
    );
    assert_ne!(project_bindings_dir(project_root), project_cache_dir(project_root));
    assert_ne!(project_shaders_dir(project_root), project_cache_dir(project_root));
    assert_ne!(project_shaders_dir(project_root), project_bindings_dir(project_root));
    assert_ne!(project_shaders_dir(project_root), project_packages_dir(project_root));
}

#[test]
fn build_products_root_is_beside_the_machine_local_directory() {
    let project_root = Path::new("/projects/hero");

    assert_eq!(project_builds_dir(project_root), Path::new("/projects/hero/builds"));
    assert_eq!(
        editor_scripts_native_dir(project_root).strip_prefix(project_builds_dir(project_root)),
        Ok(Path::new("editor/debug/scripts-native"))
    );
    assert_eq!(
        editor_server_scripts_native_dir(project_root),
        Path::new("/projects/hero/builds/editor/debug/scripts-native-server")
    );
}

#[test]
fn editor_script_metadata_assembly_lists_are_in_the_build_cache() {
    assert_eq!(
        editor_script_metadata_assembly_list(Path::new("/projects/hero")),
        Path::new("/projects/hero/caches/builds/script-metadata/editor-assemblies.txt")
    );
    assert_eq!(
        editor_server_script_metadata_assembly_list(Path::new("/projects/hero")),
        Path::new("/projects/hero/caches/builds/script-metadata/editor-server-assemblies.txt")
    );
}
