use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{
    EDITOR_BUILD_MANIFEST_FILE, EditorPackageBuildManifest, parse_editor_package_build_manifest_v1,
};
use acacia_paths::install::InstallLayout;
use acacia_project::manifest::ProjectManifest;

pub fn validate_startup_editor_package_support(project_root: &Path) -> Result<(), String> {
    let Some(manifest) = startup_editor_package_manifest()? else {
        return Ok(());
    };
    let missing = missing_editor_packages_for_project(&manifest, project_root)?;
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "project requires packages unsupported by this editor build ({}): {}",
            manifest.mode,
            missing.join(", ")
        ))
    }
}

fn startup_editor_package_manifest() -> Result<Option<EditorPackageBuildManifest>, String> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_PACKAGE_MANIFEST").map(PathBuf::from) {
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("read {}: {err}", path.display()))?;
        let manifest = parse_editor_package_build_manifest_v1(&text)
            .map_err(|err| format!("parse {}: {err}", path.display()))?;
        return Ok(Some(manifest));
    }

    let executable = std::env::current_exe()
        .map_err(|err| format!("resolve current editor executable: {err}"))?;
    let Some(path) = startup_editor_package_manifest_path(&executable).filter(|path| path.exists())
    else {
        return Ok(None);
    };
    let text =
        std::fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = parse_editor_package_build_manifest_v1(&text)
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    Ok(Some(manifest))
}

/// The package manifest an installed editor ships; cargo output has none.
fn startup_editor_package_manifest_path(executable: &Path) -> Option<PathBuf> {
    let layout = InstallLayout::of_executable(executable)?;
    Some(
        layout
            .bundle()?
            .resources_dir()
            .join(EDITOR_BUILD_MANIFEST_FILE),
    )
}

/// The engine packages a project enables, with the packages they require.
pub fn enabled_packages_for_project(project_root: &Path) -> Result<Vec<String>, String> {
    let project_manifest = ProjectManifest::load(project_root)
        .map_err(|err| format!("load project manifest at {}: {err}", project_root.display()))?;
    let packages = project_manifest
        .resolve_engine_packages()
        .map_err(|err| format!("resolve project engine packages: {err}"))?;
    Ok(packages.enabled().to_vec())
}

/// The editor plugins of the packages a project enables, with the packages
/// they require.
pub fn editor_plugins_for_project(project_root: &Path) -> Result<BTreeSet<String>, String> {
    let packages = enabled_packages_for_project(project_root)?;
    Ok(acacia_engine_packages::editor_plugins_for_packages(
        packages.iter().map(String::as_str),
    ))
}

pub fn missing_editor_packages_for_project(
    manifest: &EditorPackageBuildManifest,
    project_root: &Path,
) -> Result<Vec<String>, String> {
    let project_manifest = ProjectManifest::load(project_root)
        .map_err(|err| format!("load project manifest at {}: {err}", project_root.display()))?;
    let packages = project_manifest
        .resolve_engine_packages()
        .map_err(|err| format!("resolve project engine packages: {err}"))?;
    Ok(manifest.missing_packages(&packages))
}

#[cfg(test)]
#[path = "tests/project_packages/mod.rs"]
mod tests;
