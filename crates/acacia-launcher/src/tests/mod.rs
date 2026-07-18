use super::*;
use std::cell::RefCell;

struct MockTrash {
    paths: RefCell<Vec<PathBuf>>,
}

impl MockTrash {
    fn new() -> Self {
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

fn packages(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

fn profile_packages(id: &str) -> Vec<String> {
    let mut packages = acacia_engine_packages::resolve_bundled_editor_build_profile(id)
        .unwrap()
        .profile
        .packages;
    packages.retain(|package| {
        package != "*"
            && acacia_engine_packages::package_spec(package)
                .map_or(true, |spec| spec.domain != EnginePackageDomain::Editor)
    });
    if !packages.is_empty() {
        packages.push(acacia_engine_packages::host_platform_package_id().to_string());
    }
    packages
}

fn write_editor_manifest(dir: &Path, mode: &str, requested: &[&str]) -> EditorPackageBuildManifest {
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

mod launch_and_lifecycle;
mod projects;
