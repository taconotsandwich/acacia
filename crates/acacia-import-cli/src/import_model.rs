//! External model staging for `acacia import <source>`.
//!
//! Stages an external model source plus its discovered local dependencies into
//! the project's `assets/imported/` directory, configures the model importer's
//! registry-backed settings, and triggers import.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use acacia_asset::{AssetKey, AssetRegistryError, ImportTarget, ImporterSettings};
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ImportOptions, ProjectImportService};

use crate::error::ImportCliError;

mod format;

use format::ModelFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StagedDependencyKind {
    Auxiliary,
    Texture,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ModelDependency {
    reference: String,
    source_relative_path: PathBuf,
    source_path: PathBuf,
    kind: StagedDependencyKind,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedDependency {
    pub reference: String,
    pub source_relative_path: PathBuf,
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub kind: StagedDependencyKind,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportModelReport {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub asset_id: AssetId,
    pub staged_dependencies: Vec<StagedDependency>,
    pub imported_texture_ids: Vec<AssetId>,
    pub duration_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedModel {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub staged_dependencies: Vec<StagedDependency>,
}

pub fn cmd_import_source(
    project_dir: &Path,
    source_path: &Path,
    platform: &str,
    role: acacia_asset::ImportRole,
    publish_baseline: bool,
) -> Result<ImportModelReport, ImportCliError> {
    let target = ImportTarget::for_role(platform, role)?;
    let host_role = match role {
        acacia_asset::ImportRole::Editor | acacia_asset::ImportRole::Client => HostPluginRole::Client,
        acacia_asset::ImportRole::Server => HostPluginRole::Server,
    };
    let report = import_model_for_target(project_dir, source_path, &target, host_role)?;
    if publish_baseline {
        acacia_asset::ProjectImportStore::publish_baseline(project_dir)?;
    }
    Ok(report)
}

fn import_model_for_target(
    project_dir: &Path,
    source_path: &Path,
    target: &ImportTarget,
    role: HostPluginRole,
) -> Result<ImportModelReport, ImportCliError> {
    let staged = stage_external_model(project_dir, source_path)?;
    let import_service = ProjectImportService::open(project_dir, role, target)?;
    import_staged_model(project_dir, staged, &import_service)
}

#[cfg(feature = "import-worker-fixtures")]
pub fn cmd_import_model_with_service(
    project_dir: &Path,
    source_path: &Path,
    import_service: &ProjectImportService,
) -> Result<ImportModelReport, ImportCliError> {
    validate_import_service(project_dir, import_service)?;
    let staged = stage_external_model(project_dir, source_path)?;
    import_staged_model(project_dir, staged, import_service)
}

#[cfg(feature = "import-worker-fixtures")]
fn validate_import_service(project_dir: &Path, import_service: &ProjectImportService) -> Result<(), ImportCliError> {
    let project_root = project_dir.canonicalize()?;
    if import_service.project_root() != project_root.as_path() {
        return Err(ImportCliError::ServiceProjectMismatch {
            service_root: import_service.project_root().to_path_buf(),
            required_root: project_root,
        });
    }
    let target = ImportTarget::default();
    if import_service.target() != &target {
        return Err(ImportCliError::ServiceTargetMismatch {
            service_target: import_service.target().clone(),
            required_target: target,
        });
    }
    Ok(())
}

fn import_staged_model(
    project_dir: &Path,
    staged: StagedModel,
    import_service: &ProjectImportService,
) -> Result<ImportModelReport, ImportCliError> {
    let _span = tracing::info_span!(
        target: "acacia::import_cli",
        "cmd_import_source",
        source = %staged.source_path.display(),
    )
    .entered();
    let started = std::time::Instant::now();
    let asset_dir = project_dir.join("assets");
    let catalog = import_service.catalog_snapshot()?;
    let default_settings = catalog
        .default_binding_for_source(&staged.staged_path)?
        .settings()
        .clone();
    let mut texture_references = BTreeSet::new();
    for dependency in &staged.staged_dependencies {
        if dependency.kind != StagedDependencyKind::Texture {
            continue;
        }
        let binding = catalog
            .default_binding_for_source(&dependency.staged_path)
            .map_err(|source| ImportCliError::MissingTextureImporter {
                reference: dependency.reference.clone(),
                source: Box::new(source),
            })?;
        if binding.importer_id() != "image" {
            return Err(ImportCliError::UnexpectedTextureImporter {
                reference: dependency.reference.clone(),
                importer_id: binding.importer_id().to_string(),
            });
        }
        texture_references.insert(dependency.reference.clone());
    }
    let staged_model_key = staged_asset_key(&asset_dir, &staged.staged_path)?;
    let mut transaction = import_service.begin()?;
    let base_settings = transaction
        .registry()
        .lookup_by_key(&staged_model_key)
        .and_then(|entry| entry.importer())
        .map(|binding| binding.settings().clone())
        .unwrap_or(default_settings);

    let mut imported_texture_ids = Vec::new();
    let mut imported_textures = BTreeMap::new();
    for dependency in &staged.staged_dependencies {
        if !texture_references.contains(&dependency.reference) {
            continue;
        }

        let outcome = transaction.import_file_with_options(&dependency.staged_path, ImportOptions { force: true })?;
        imported_texture_ids.push(outcome.asset_id);
        let staged_key = staged_asset_key(&asset_dir, &dependency.staged_path)?;
        if imported_textures
            .insert(dependency.reference.clone(), staged_key.to_string())
            .is_some()
        {
            return Err(ImportCliError::DuplicateTextureReference {
                reference: dependency.reference.clone(),
            });
        }
    }

    let settings = model_import_settings(&base_settings, &imported_textures)?;
    transaction.configure_importer_settings(&staged.staged_path, settings)?;
    let asset_id = transaction
        .import_file_with_options(&staged.staged_path, ImportOptions { force: true })?
        .asset_id;
    transaction.commit()?;

    Ok(ImportModelReport {
        source_path: staged.source_path,
        staged_path: staged.staged_path,
        asset_id,
        staged_dependencies: staged.staged_dependencies,
        imported_texture_ids,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

fn staged_asset_key(asset_dir: &Path, staged_path: &Path) -> Result<AssetKey, ImportCliError> {
    let relative = staged_path
        .strip_prefix(asset_dir)
        .map_err(|_| ImportCliError::StagedPathOutsideAssets {
            path: staged_path.to_path_buf(),
        })?;
    let reference = relative.to_str().ok_or_else(|| ImportCliError::StagedPathNotUtf8 {
        path: staged_path.to_path_buf(),
    })?;
    #[cfg(not(windows))]
    if reference.contains('\\') {
        return Err(ImportCliError::StagedPathBackslash {
            path: staged_path.to_path_buf(),
        });
    }
    #[cfg(windows)]
    let normalized = reference.replace('\\', "/");
    #[cfg(windows)]
    let reference = normalized.as_str();
    AssetKey::project(reference).map_err(|source| ImportCliError::InvalidStagedAssetKey {
        reference: reference.to_string(),
        source,
    })
}

pub fn stage_external_model(project_dir: &Path, source_path: &Path) -> Result<StagedModel, ImportCliError> {
    if !source_path.try_exists()? {
        return Err(ImportCliError::ModelSourceNotFound {
            path: source_path.to_path_buf(),
        });
    }
    let format = ModelFormat::from_path(source_path).ok_or_else(|| ImportCliError::UnsupportedModelFormat {
        path: source_path.to_path_buf(),
    })?;

    let source_path = source_path.canonicalize()?;
    let mut dependencies = Vec::new();
    let mut seen = BTreeMap::new();
    for dependency in format.dependencies(&source_path)? {
        if let Some(existing) = seen.get(&dependency.reference) {
            if existing
                != &(
                    dependency.source_relative_path.clone(),
                    dependency.source_path.clone(),
                    dependency.kind,
                )
            {
                return Err(ImportCliError::InconsistentDependencyReference {
                    reference: dependency.reference.clone(),
                });
            }
            continue;
        }
        seen.insert(
            dependency.reference.clone(),
            (
                dependency.source_relative_path.clone(),
                dependency.source_path.clone(),
                dependency.kind,
            ),
        );
        dependencies.push(dependency);
    }

    stage_external_model_with_dependencies(project_dir, &source_path, &dependencies)
}

fn stage_external_model_with_dependencies(
    project_dir: &Path,
    source_path: &Path,
    dependencies: &[ModelDependency],
) -> Result<StagedModel, ImportCliError> {
    let source_name = source_path
        .file_name()
        .ok_or_else(|| ImportCliError::MissingModelSourceComponent {
            path: source_path.to_path_buf(),
            component: "file name",
        })?;
    let stem = source_path
        .file_stem()
        .ok_or_else(|| ImportCliError::MissingModelSourceComponent {
            path: source_path.to_path_buf(),
            component: "file stem",
        })?;
    let stage_dir = project_dir
        .join("assets")
        .join("imported")
        .join(sanitize_import_folder(&stem.to_string_lossy()));
    let staged_path = stage_dir.join(source_name);
    let mut staged_dependencies = Vec::new();
    let mut destinations = BTreeMap::from([(staged_collision_key(&staged_path), source_path.display().to_string())]);
    let source_dir = source_path
        .parent()
        .ok_or_else(|| ImportCliError::MissingModelSourceComponent {
            path: source_path.to_path_buf(),
            component: "parent directory",
        })?;
    for dependency in dependencies {
        validate_model_reference(&dependency.reference)?;
        if !dependency.source_path.try_exists()? {
            return Err(ImportCliError::ModelDependencyNotFound {
                reference: dependency.reference.clone(),
                path: dependency.source_path.clone(),
            });
        }

        let canonical_source = dependency.source_path.canonicalize()?;
        let actual_relative = source_relative_path(source_dir, &canonical_source)?;
        let authored_relative = safe_relative_dependency_path(&dependency.source_relative_path.to_string_lossy())?;
        if actual_relative != authored_relative {
            return Err(ImportCliError::DependencyPathMismatch {
                reference: dependency.reference.clone(),
                relative_path: dependency.source_relative_path.clone(),
            });
        }
        let destination = dependency_destination_path(&stage_dir, &authored_relative);
        if let Some(existing) = destinations.insert(staged_collision_key(&destination), dependency.reference.clone()) {
            return Err(ImportCliError::StagedPathCollision {
                first: existing,
                second: dependency.reference.clone(),
                staged_path: destination,
            });
        }
        staged_dependencies.push(StagedDependency {
            reference: dependency.reference.clone(),
            source_relative_path: authored_relative,
            source_path: canonical_source,
            staged_path: destination,
            kind: dependency.kind,
        });
    }

    reject_symlinked_staging_path(project_dir, &stage_dir)?;
    std::fs::create_dir_all(&stage_dir)?;
    reject_symlinked_staging_path(project_dir, &staged_path)?;
    copy_if_different(source_path, &staged_path)?;
    for dependency in &staged_dependencies {
        let parent = dependency
            .staged_path
            .parent()
            .ok_or_else(|| ImportCliError::StagedDependencyMissingParent {
                path: dependency.staged_path.clone(),
            })?;
        reject_symlinked_staging_path(project_dir, parent)?;
        std::fs::create_dir_all(parent)?;
        reject_symlinked_staging_path(project_dir, &dependency.staged_path)?;
        copy_if_different(&dependency.source_path, &dependency.staged_path)?;
    }

    Ok(StagedModel {
        source_path: source_path.to_path_buf(),
        staged_path,
        staged_dependencies,
    })
}

fn source_relative_path(source_dir: &Path, file: &Path) -> Result<PathBuf, ImportCliError> {
    let relative = file
        .strip_prefix(source_dir)
        .map_err(|_| ImportCliError::DependencyOutsideSourceDirectory {
            path: file.to_path_buf(),
        })?;
    if relative.as_os_str().is_empty() {
        return Err(ImportCliError::EmptyDependencyPath {
            path: file.to_path_buf(),
        });
    }
    safe_relative_dependency_path(&relative.to_string_lossy())
}

fn sanitize_import_folder(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let out = out.trim_matches(['.', '_', '-']);
    if out.is_empty() {
        "model".to_string()
    } else {
        out.to_string()
    }
}

fn dependency_destination_path(stage_dir: &Path, relative: &Path) -> PathBuf {
    stage_dir.join(relative)
}

fn validate_model_reference(reference: &str) -> Result<(), ImportCliError> {
    let path_reference = reference
        .strip_prefix("file://")
        .or_else(|| reference.strip_prefix("file:"))
        .unwrap_or(reference);
    safe_relative_dependency_path(path_reference).map(|_| ())
}

fn safe_relative_dependency_path(reference: &str) -> Result<PathBuf, ImportCliError> {
    #[cfg(not(windows))]
    if reference.contains('\\') {
        return Err(ImportCliError::DependencyReferenceBackslash {
            reference: reference.to_string(),
        });
    }
    let path = Path::new(reference);
    if path.is_absolute() {
        return Err(ImportCliError::AbsoluteDependencyReference {
            reference: reference.to_string(),
        });
    }

    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            _ => {
                return Err(ImportCliError::EscapingDependencyReference {
                    reference: reference.to_string(),
                });
            }
        }
    }
    if out.as_os_str().is_empty() {
        Err(ImportCliError::EmptyDependencyReference)
    } else {
        Ok(out)
    }
}

fn copy_if_different(source: &Path, destination: &Path) -> Result<(), ImportCliError> {
    match std::fs::symlink_metadata(destination) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(ImportCliError::StagedPathSymlink {
                    path: destination.to_path_buf(),
                });
            }
            if destination.canonicalize()? == source {
                return Ok(());
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    std::fs::copy(source, destination)?;
    Ok(())
}

fn staged_collision_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_ascii_lowercase()
}

fn reject_symlinked_staging_path(root: &Path, path: &Path) -> Result<(), ImportCliError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| ImportCliError::StagedPathOutsideProject {
            path: path.to_path_buf(),
        })?;
    let mut current = root.to_path_buf();
    reject_symlink(&current)?;
    for component in relative.components() {
        current.push(component.as_os_str());
        reject_symlink(&current)?;
    }
    Ok(())
}

fn reject_symlink(path: &Path) -> Result<(), ImportCliError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(ImportCliError::StagedPathTraversesSymlink {
            path: path.to_path_buf(),
        }),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn model_import_settings(
    defaults: &ImporterSettings,
    textures: &BTreeMap<String, String>,
) -> Result<ImporterSettings, ImportCliError> {
    let mut values = defaults.values().clone();
    values.insert(
        "textures".to_string(),
        acacia_binary::Value::Table(
            textures
                .iter()
                .map(|(reference, asset_key)| (reference.clone(), acacia_binary::Value::String(asset_key.clone())))
                .collect(),
        ),
    );
    ImporterSettings::new(values)
        .map_err(AssetRegistryError::from)
        .map_err(ImportCliError::from)
}

#[cfg(test)]
#[path = "tests/import_model/mod.rs"]
mod tests;
