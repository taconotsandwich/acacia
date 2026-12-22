//! Fixtures the launcher's module tests share.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use acacia_engine_packages::{EditorPackageBuildManifest, EnginePackageDomain, resolve_engine_packages};

use crate::LauncherError;
use crate::config::LauncherConfig;
use crate::presentation::LauncherController;
use crate::store::{LauncherStore, Trash};

/// A controller that keeps its files and its projects in `root`.
pub(crate) fn controller(root: &Path) -> LauncherController {
    LauncherController::new(
        LauncherStore::at(root.join("user-data")),
        LauncherConfig {
            project_root: root.join("projects"),
            ..Default::default()
        },
        None,
    )
}

pub(crate) struct MockTrash {
    pub(crate) paths: RefCell<Vec<PathBuf>>,
}

impl MockTrash {
    pub(crate) fn new() -> Self {
        Self {
            paths: RefCell::new(Vec::new()),
        }
    }
}

impl Trash for MockTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        self.paths.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
}

pub(crate) fn packages(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

pub(crate) fn profile_packages(id: &str) -> Vec<String> {
    let mut packages = acacia_engine_packages::resolve_bundled_editor_build_profile(id)
        .unwrap()
        .profile
        .packages;
    packages.retain(|package| {
        package != "*"
            && acacia_engine_packages::package_spec(package)
                .is_none_or(|spec| spec.domain != EnginePackageDomain::Editor)
    });
    if !packages.is_empty() {
        packages.push(acacia_engine_packages::host_platform_package_id().to_string());
    }
    packages
}

pub(crate) fn write_editor_manifest(dir: &Path, mode: &str, requested: &[&str]) -> EditorPackageBuildManifest {
    fs::create_dir_all(dir).unwrap();
    let packages = resolve_engine_packages(requested.iter().copied()).unwrap();
    let manifest = EditorPackageBuildManifest::new(mode, &packages);
    fs::write(
        dir.join(acacia_engine_packages::EDITOR_BUILD_MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    manifest
}

/// A pid that used to be real but has already exited.
pub(crate) fn exited_pid() -> u32 {
    let mut exited = Command::new("true").spawn().unwrap();
    let pid = exited.id();
    exited.wait().unwrap();
    pid
}
