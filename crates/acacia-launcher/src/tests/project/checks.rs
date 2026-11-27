use std::fs;
use std::path::{Path, PathBuf};

use acacia_engine_identity::ENGINE_VERSION;
use acacia_engine_packages::{EditorPackageBuildManifest, host_platform_package_id, resolve_engine_packages};

use super::*;
use crate::config::LauncherConfig;
use crate::project::{ProjectInfo, project_info, scan_projects_with_editor_manifest};

/// A launcher config whose project root is `root`.
fn config(root: &Path) -> LauncherConfig {
    LauncherConfig {
        project_root: root.into(),
        ..Default::default()
    }
}

/// Write a project named `name` under `root` whose `acacia.toml` names
/// engine `version` and enables `packages`.
fn write_project(root: &Path, name: &str, version: &str, packages: &[&str]) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(&path).unwrap();
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        path.join("acacia.toml"),
        format!(
            "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[engine]\nversion = \
             \"{version}\"\n\n[engine.packages]\nenabled = [{enabled}]\n"
        ),
    )
    .unwrap();
    path
}

fn info(root: &Path, path: PathBuf) -> ProjectInfo {
    project_info(&config(root), path, None)
}

#[test]
fn a_project_on_this_engine_with_a_platform_target_passes_every_check() {
    let root = tempfile::tempdir().unwrap();
    let path = write_project(root.path(), "clean", ENGINE_VERSION, &[host_platform_package_id()]);
    let project = info(root.path(), path);
    assert_eq!(project.checks, []);
    assert_eq!(project.engine_version.as_deref(), Some(ENGINE_VERSION));
    assert!(project.valid);
    assert!(!project.platform_targets.is_empty());
}

#[test]
fn another_engine_version_is_reported_but_the_project_still_opens() {
    let root = tempfile::tempdir().unwrap();
    let path = write_project(root.path(), "older", "0.0.1-other", &[host_platform_package_id()]);
    let project = info(root.path(), path);
    let check = ProjectCheck::EngineVersion {
        project: "0.0.1-other".into(),
        engine: ENGINE_VERSION.into(),
    };
    assert_eq!(project.checks, std::slice::from_ref(&check));
    assert_eq!(project.engine_version.as_deref(), Some("0.0.1-other"));
    assert!(project.valid);
    assert!(!check.blocks_open());
    assert_eq!(
        check.detail(),
        format!("The project names engine 0.0.1-other; this engine is {ENGINE_VERSION}.")
    );
}

#[test]
fn a_missing_folder_fails_the_folder_check() {
    let root = tempfile::tempdir().unwrap();
    let project = info(root.path(), root.path().join("gone"));
    assert_eq!(project.checks, [ProjectCheck::FolderMissing]);
    assert_eq!(project.engine_version, None);
    assert!(!project.valid);
    assert!(ProjectCheck::FolderMissing.blocks_open());
}

#[test]
fn a_manifest_that_does_not_load_fails_the_manifest_check() {
    let root = tempfile::tempdir().unwrap();
    let broken = root.path().join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("acacia.toml"), "[invalid").unwrap();
    let empty = root.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    for path in [broken, empty] {
        let project = info(root.path(), path.clone());
        let [ProjectCheck::ManifestError(error)] = project.checks.as_slice() else {
            panic!("{}: {:?}", path.display(), project.checks);
        };
        assert_eq!(*error, project.status);
        assert!(ProjectCheck::ManifestError(error.clone()).blocks_open());
        assert!(!project.valid);
    }
}

#[test]
fn a_package_this_engine_does_not_know_fails_the_package_check() {
    let root = tempfile::tempdir().unwrap();
    let path = write_project(root.path(), "future", ENGINE_VERSION, &["acacia-teleport"]);
    let project = info(root.path(), path);
    let check = ProjectCheck::UnsupportedPackages(vec!["acacia-teleport".into()]);
    assert_eq!(project.checks, std::slice::from_ref(&check));
    assert!(!project.valid);
    assert!(check.blocks_open());
    assert_eq!(check.detail(), "Not in this build: acacia-teleport");
}

#[test]
fn a_package_the_editor_build_lacks_fails_the_package_check() {
    let root = tempfile::tempdir().unwrap();
    write_project(
        root.path(),
        "rendered",
        ENGINE_VERSION,
        &["acacia-rendering3d", host_platform_package_id()],
    );
    let editor = resolve_engine_packages([host_platform_package_id()]).unwrap();
    let manifest = EditorPackageBuildManifest::new("core", &editor);
    let projects = scan_projects_with_editor_manifest(&config(root.path()), Some(&manifest));
    let [project] = projects.as_slice() else {
        panic!("{projects:?}");
    };
    assert!(!project.valid);
    let [ProjectCheck::UnsupportedPackages(missing)] = project.checks.as_slice() else {
        panic!("{:?}", project.checks);
    };
    assert!(missing.iter().any(|package| package == "acacia-rendering3d"));
    assert!(!missing.iter().any(|package| package == host_platform_package_id()));
}

#[test]
fn no_platform_package_is_reported_but_the_project_still_opens() {
    let root = tempfile::tempdir().unwrap();
    let path = write_project(root.path(), "nowhere", ENGINE_VERSION, &[]);
    let project = info(root.path(), path);
    assert_eq!(project.checks, [ProjectCheck::NoPlatformTarget]);
    assert!(project.valid);
    assert!(!ProjectCheck::NoPlatformTarget.blocks_open());
}

#[test]
fn every_check_has_a_title() {
    let titles: Vec<_> = [
        ProjectCheck::EngineVersion {
            project: "1".into(),
            engine: "2".into(),
        },
        ProjectCheck::FolderMissing,
        ProjectCheck::ManifestError("bad".into()),
        ProjectCheck::UnsupportedPackages(Vec::new()),
        ProjectCheck::NoPlatformTarget,
    ]
    .iter()
    .map(ProjectCheck::title)
    .collect();
    assert_eq!(
        titles,
        [
            "Engine version differs",
            "Folder missing",
            "Manifest error",
            "Package not supported",
            "No platform target",
        ]
    );
}
