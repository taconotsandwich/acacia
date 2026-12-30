use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{
    EDITOR_BUILD_MANIFEST_FILE, EditorPackageBuildManifest, EditorPackageBuildManifestParseError,
    parse_editor_package_build_manifest,
};
use acacia_paths::install::InstallLayout;
use acacia_project::manifest::{ManifestError, ProjectManifest};

#[derive(Debug, thiserror::Error)]
pub enum ProjectPackagesError {
    #[error("project requires packages unsupported by this editor build ({mode}): {}", missing.join(", "))]
    UnsupportedPackages { mode: String, missing: Vec<String> },

    #[error("read {}: {source}", path.display())]
    ReadBuildManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("parse {}: {source}", path.display())]
    ParseBuildManifest {
        path: PathBuf,
        #[source]
        source: EditorPackageBuildManifestParseError,
    },

    #[error("resolve current editor executable: {0}")]
    CurrentExecutable(#[source] std::io::Error),

    #[error("load project manifest at {}: {source}", path.display())]
    LoadProjectManifest {
        path: PathBuf,
        #[source]
        source: Box<ManifestError>,
    },

    #[error("resolve project engine packages: {0}")]
    ResolveEnginePackages(#[source] Box<ManifestError>),
}

pub fn validate_startup_editor_package_support(project_root: &Path) -> Result<(), ProjectPackagesError> {
    let Some(manifest) = startup_editor_package_manifest()? else {
        return Ok(());
    };
    let missing = missing_editor_packages_for_project(&manifest, project_root)?;
    if missing.is_empty() {
        Ok(())
    } else {
        Err(ProjectPackagesError::UnsupportedPackages {
            mode: manifest.mode,
            missing,
        })
    }
}

fn startup_editor_package_manifest() -> Result<Option<EditorPackageBuildManifest>, ProjectPackagesError> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_PACKAGE_MANIFEST").map(PathBuf::from) {
        let text = std::fs::read_to_string(&path).map_err(|source| ProjectPackagesError::ReadBuildManifest {
            path: path.clone(),
            source,
        })?;
        let manifest =
            parse_editor_package_build_manifest(&text).map_err(|source| ProjectPackagesError::ParseBuildManifest {
                path: path.clone(),
                source,
            })?;
        return Ok(Some(manifest));
    }

    let executable = std::env::current_exe().map_err(ProjectPackagesError::CurrentExecutable)?;
    let Some(path) = startup_editor_package_manifest_path(&executable).filter(|path| path.exists()) else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|source| ProjectPackagesError::ReadBuildManifest {
        path: path.clone(),
        source,
    })?;
    let manifest =
        parse_editor_package_build_manifest(&text).map_err(|source| ProjectPackagesError::ParseBuildManifest {
            path: path.clone(),
            source,
        })?;
    Ok(Some(manifest))
}

/// The package manifest an installed editor ships; cargo output has none.
fn startup_editor_package_manifest_path(executable: &Path) -> Option<PathBuf> {
    let layout = InstallLayout::of_executable(executable)?;
    Some(layout.bundle()?.resources_dir().join(EDITOR_BUILD_MANIFEST_FILE))
}

/// The engine packages a project enables, with the packages they require.
pub fn enabled_packages_for_project(project_root: &Path) -> Result<Vec<String>, ProjectPackagesError> {
    let project_manifest = load_project_manifest(project_root)?;
    let packages = project_manifest
        .resolve_engine_packages()
        .map_err(|source| ProjectPackagesError::ResolveEnginePackages(Box::new(source)))?;
    Ok(packages.enabled().to_vec())
}

/// The editor plugins of the packages a project enables, with the packages
/// they require.
pub fn editor_plugins_for_project(project_root: &Path) -> Result<BTreeSet<String>, ProjectPackagesError> {
    let packages = enabled_packages_for_project(project_root)?;
    Ok(acacia_engine_packages::editor_plugins_for_packages(
        packages.iter().map(String::as_str),
    ))
}

pub fn missing_editor_packages_for_project(
    manifest: &EditorPackageBuildManifest,
    project_root: &Path,
) -> Result<Vec<String>, ProjectPackagesError> {
    let project_manifest = load_project_manifest(project_root)?;
    let packages = project_manifest
        .resolve_engine_packages()
        .map_err(|source| ProjectPackagesError::ResolveEnginePackages(Box::new(source)))?;
    Ok(manifest.missing_packages(&packages))
}

fn load_project_manifest(project_root: &Path) -> Result<ProjectManifest, ProjectPackagesError> {
    let manifest_path = acacia_project::manifest::find_project_manifest(project_root).map_err(|source| {
        ProjectPackagesError::LoadProjectManifest {
            path: project_root.to_path_buf(),
            source: Box::new(source),
        }
    })?;
    ProjectManifest::load_from_path(&manifest_path).map_err(|source| ProjectPackagesError::LoadProjectManifest {
        path: manifest_path,
        source: Box::new(source),
    })
}

#[cfg(test)]
#[path = "tests/project_packages/mod.rs"]
mod tests;
