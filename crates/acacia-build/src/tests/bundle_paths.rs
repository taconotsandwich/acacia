use std::path::Path;

use acacia_asset::RuntimeRole;
use acacia_project::manifest::ProjectManifest;

use crate::build::BuildPaths;
use crate::platform::{BuildProfile, TargetPlatform};

/// The paths of the `name` client product of the project at `project` for
/// `target`, bundled into `output`.
pub(crate) fn bundle_paths(project: &Path, target: TargetPlatform, name: &str, output: &Path) -> BuildPaths {
    BuildPaths::new(
        project,
        RuntimeRole::Client,
        target,
        BuildProfile::Dev,
        None,
        name.to_owned(),
    )
    .with_bundle_dir(output.to_path_buf())
}

/// Like [`bundle_paths`], with a stand-in executable where the linker leaves it.
pub(crate) fn linked_paths(project: &Path, target: TargetPlatform, name: &str, output: &Path) -> BuildPaths {
    let paths = bundle_paths(project, target, name, output);
    write_linked_executable(&paths, "fake executable");
    paths
}

pub(crate) fn write_linked_executable(paths: &BuildPaths, contents: impl AsRef<[u8]>) {
    let executable = paths
        .linked_executable()
        .expect("a desktop target has a linked executable");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(executable, contents).unwrap();
}

/// The manifest of the project at `project`, the default one when it has none.
pub(crate) fn project_manifest(project: &Path) -> ProjectManifest {
    if acacia_project::manifest::find_project_manifest(project).is_ok() {
        ProjectManifest::load(project).unwrap()
    } else {
        ProjectManifest::default()
    }
}
