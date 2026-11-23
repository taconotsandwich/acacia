//! External model staging for `acacia import <source>`.
//!
//! Stages an external model source plus its discovered local dependencies into
//! the project's `assets/imported/` directory, configures the model importer's
//! registry-backed settings, and triggers import.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportTarget, ImporterSettingValue, ImporterSettings,
};
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ImportOptions, ProjectImportService};

use crate::error::ImportCliError as CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelFormat {
    Fbx,
    Gltf,
    Glb,
    Obj,
}

impl ModelFormat {
    fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension().and_then(|ext| ext.to_str())?;
        match ext.to_ascii_lowercase().as_str() {
            "fbx" => Some(Self::Fbx),
            "gltf" => Some(Self::Gltf),
            "glb" => Some(Self::Glb),
            "obj" => Some(Self::Obj),
            _ => None,
        }
    }

    fn dependencies(self, source: &Path) -> Result<Vec<ModelDependency>, CliError> {
        let source_dir = source.parent().ok_or_else(|| {
            CliError::Other(format!(
                "model source has no parent directory: {}",
                source.display()
            ))
        })?;
        let discovered: Vec<(String, PathBuf, bool)> = match self {
            #[cfg(feature = "acacia-import-fbx")]
            Self::Fbx => discovered(acacia_fbx::fbx_model_dependencies(source, source_dir)),
            #[cfg(feature = "acacia-import-obj")]
            Self::Obj => discovered(acacia_obj::obj_model_dependencies(source, source_dir)),
            #[cfg(feature = "acacia-import-gltf")]
            Self::Gltf | Self::Glb => {
                discovered(acacia_gltf::gltf_model_dependencies(source, source_dir))
            }
            #[cfg(not(feature = "acacia-import-fbx"))]
            Self::Fbx => Err(uncompiled_format(source, "acacia-import-fbx")),
            #[cfg(not(feature = "acacia-import-obj"))]
            Self::Obj => Err(uncompiled_format(source, "acacia-import-obj")),
            #[cfg(not(feature = "acacia-import-gltf"))]
            Self::Gltf | Self::Glb => Err(uncompiled_format(source, "acacia-import-gltf")),
        }?;
        let mut dependencies = Vec::with_capacity(discovered.len());
        for (reference, source_path, texture) in discovered {
            validate_model_reference(&reference)?;
            dependencies.push(ModelDependency {
                reference,
                source_relative_path: source_relative_path(source_dir, &source_path)?,
                source_path,
                kind: if texture {
                    StagedDependencyKind::Texture
                } else {
                    StagedDependencyKind::Auxiliary
                },
            });
        }
        Ok(dependencies)
    }
}

/// The reference, source path and texture flag of every local file a model
/// format's parser found beside the source.
#[cfg(any(
    feature = "acacia-import-fbx",
    feature = "acacia-import-gltf",
    feature = "acacia-import-obj"
))]
fn discovered(
    found: Result<Vec<acacia_model_import::ModelSourceDependency>, AssetRegistryError>,
) -> Result<Vec<(String, PathBuf, bool)>, CliError> {
    Ok(found?
        .into_iter()
        .map(|dependency| {
            (
                dependency.reference().to_owned(),
                dependency.source_path().to_owned(),
                dependency.is_texture(),
            )
        })
        .collect())
}

/// Each model format's parser comes with its import package; a CLI built
/// without that package cannot stage the format.
#[cfg(not(all(
    feature = "acacia-import-fbx",
    feature = "acacia-import-gltf",
    feature = "acacia-import-obj"
)))]
fn uncompiled_format(source: &Path, package: &str) -> CliError {
    CliError::Other(format!(
        "{} needs the {package} engine package, which this build does not compile",
        source.display()
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedDependency {
    pub reference: String,
    pub source_relative_path: PathBuf,
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub kind: StagedDependencyKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportModelReport {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub asset_id: AssetId,
    pub staged_dependencies: Vec<StagedDependency>,
    pub imported_texture_ids: Vec<AssetId>,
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
) -> Result<ImportModelReport, CliError> {
    let target = ImportTarget::for_role(platform, role)
        .map_err(|error| CliError::Other(error.to_string()))?;
    let host_role = match role {
        acacia_asset::ImportRole::Editor | acacia_asset::ImportRole::Client => {
            HostPluginRole::Client
        }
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
) -> Result<ImportModelReport, CliError> {
    let staged = stage_external_model(project_dir, source_path)?;
    let import_service = ProjectImportService::open(project_dir, role, target)?;
    import_staged_model(project_dir, staged, &import_service)
}

#[cfg(feature = "import-worker-fixtures")]
pub fn cmd_import_model_with_service(
    project_dir: &Path,
    source_path: &Path,
    import_service: &ProjectImportService,
) -> Result<ImportModelReport, CliError> {
    validate_import_service(project_dir, import_service)?;
    let staged = stage_external_model(project_dir, source_path)?;
    import_staged_model(project_dir, staged, import_service)
}

#[cfg(feature = "import-worker-fixtures")]
fn validate_import_service(
    project_dir: &Path,
    import_service: &ProjectImportService,
) -> Result<(), CliError> {
    let project_root = project_dir.canonicalize()?;
    if import_service.project_root() != project_root.as_path() {
        return Err(CliError::Other(format!(
            "import-model service project root '{}' does not match the required project root '{}'",
            import_service.project_root().display(),
            project_root.display()
        )));
    }
    let target = ImportTarget::default();
    if import_service.target() != &target {
        return Err(CliError::Other(format!(
            "import-model service target {:?} does not match the required target {:?}",
            import_service.target(),
            target
        )));
    }
    Ok(())
}

fn import_staged_model(
    project_dir: &Path,
    staged: StagedModel,
    import_service: &ProjectImportService,
) -> Result<ImportModelReport, CliError> {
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
            .map_err(|error| {
                CliError::Other(format!(
                    "model texture dependency '{}' has no registered image importer: {error}",
                    dependency.reference
                ))
            })?;
        if binding.importer_id() != "image" {
            return Err(CliError::Other(format!(
                "model texture dependency '{}' is owned by importer '{}' instead of 'image'",
                dependency.reference,
                binding.importer_id()
            )));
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

        let outcome = transaction
            .import_file_with_options(&dependency.staged_path, ImportOptions { force: true })?;
        imported_texture_ids.push(outcome.asset_id);
        let staged_key = staged_asset_key(&asset_dir, &dependency.staged_path)?;
        if imported_textures
            .insert(dependency.reference.clone(), staged_key.to_string())
            .is_some()
        {
            return Err(CliError::Other(format!(
                "duplicate model texture reference: {}",
                dependency.reference
            )));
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
    })
}

fn staged_asset_key(asset_dir: &Path, staged_path: &Path) -> Result<AssetKey, CliError> {
    let relative = staged_path.strip_prefix(asset_dir).map_err(|_| {
        CliError::Other(format!(
            "staged model path is outside the project asset directory: {}",
            staged_path.display()
        ))
    })?;
    let reference = relative.to_str().ok_or_else(|| {
        CliError::Other(format!(
            "staged model path is not UTF-8: {}",
            staged_path.display()
        ))
    })?;
    #[cfg(not(windows))]
    if reference.contains('\\') {
        return Err(CliError::Other(format!(
            "staged model path contains a backslash, which is not canonical on this platform: {}",
            staged_path.display()
        )));
    }
    #[cfg(windows)]
    let normalized = reference.replace('\\', "/");
    #[cfg(windows)]
    let reference = normalized.as_str();
    AssetKey::project(reference).map_err(|error| {
        CliError::Other(format!(
            "failed to author staged asset key '{reference}': {error}"
        ))
    })
}

pub fn stage_external_model(
    project_dir: &Path,
    source_path: &Path,
) -> Result<StagedModel, CliError> {
    if !source_path.try_exists()? {
        return Err(CliError::Other(format!(
            "model source does not exist: {}",
            source_path.display()
        )));
    }
    let format = ModelFormat::from_path(source_path).ok_or_else(|| {
        CliError::Other(format!(
            "expected a .fbx, .gltf, .glb, or .obj file: {}",
            source_path.display()
        ))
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
                return Err(CliError::Other(format!(
                    "model dependency reference '{}' resolves inconsistently",
                    dependency.reference
                )));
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
) -> Result<StagedModel, CliError> {
    let source_name = source_path.file_name().ok_or_else(|| {
        CliError::Other(format!(
            "model source has no file name: {}",
            source_path.display()
        ))
    })?;
    let stem = source_path.file_stem().ok_or_else(|| {
        CliError::Other(format!(
            "model source has no file stem: {}",
            source_path.display()
        ))
    })?;
    let stage_dir = project_dir
        .join("assets")
        .join("imported")
        .join(sanitize_import_folder(&stem.to_string_lossy()));
    let staged_path = stage_dir.join(source_name);
    let mut staged_dependencies = Vec::new();
    let mut destinations = BTreeMap::from([(
        staged_collision_key(&staged_path),
        source_path.display().to_string(),
    )]);
    let source_dir = source_path.parent().ok_or_else(|| {
        CliError::Other(format!(
            "model source has no parent directory: {}",
            source_path.display()
        ))
    })?;
    for dependency in dependencies {
        validate_model_reference(&dependency.reference)?;
        if !dependency.source_path.try_exists()? {
            return Err(CliError::Other(format!(
                "model dependency '{}' does not exist: {}",
                dependency.reference,
                dependency.source_path.display()
            )));
        }

        let canonical_source = dependency.source_path.canonicalize()?;
        let actual_relative = source_relative_path(source_dir, &canonical_source)?;
        let authored_relative =
            safe_relative_dependency_path(&dependency.source_relative_path.to_string_lossy())?;
        if actual_relative != authored_relative {
            return Err(CliError::Other(format!(
                "model dependency '{}' does not match its source-relative path '{}'",
                dependency.reference,
                dependency.source_relative_path.display()
            )));
        }
        let destination = dependency_destination_path(&stage_dir, &authored_relative);
        if let Some(existing) = destinations.insert(
            staged_collision_key(&destination),
            dependency.reference.clone(),
        ) {
            return Err(CliError::Other(format!(
                "model dependencies '{existing}' and '{}' map to the same staged path: {}",
                dependency.reference,
                destination.display()
            )));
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
        let parent = dependency.staged_path.parent().ok_or_else(|| {
            CliError::Other(format!(
                "staged dependency has no parent directory: {}",
                dependency.staged_path.display()
            ))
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

fn source_relative_path(source_dir: &Path, file: &Path) -> Result<PathBuf, CliError> {
    let relative = file.strip_prefix(source_dir).map_err(|_| {
        CliError::Other(format!(
            "model dependency is outside the model source directory: {}",
            file.display()
        ))
    })?;
    if relative.as_os_str().is_empty() {
        return Err(CliError::Other(format!(
            "model dependency has an empty source-relative path: {}",
            file.display()
        )));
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

fn validate_model_reference(reference: &str) -> Result<(), CliError> {
    let path_reference = reference
        .strip_prefix("file://")
        .or_else(|| reference.strip_prefix("file:"))
        .unwrap_or(reference);
    safe_relative_dependency_path(path_reference).map(|_| ())
}

fn safe_relative_dependency_path(reference: &str) -> Result<PathBuf, CliError> {
    #[cfg(not(windows))]
    if reference.contains('\\') {
        return Err(CliError::Other(format!(
            "model dependency reference contains a backslash, which is not canonical on this platform: {reference}"
        )));
    }
    let path = Path::new(reference);
    if path.is_absolute() {
        return Err(CliError::Other(format!(
            "model dependency reference must be relative: {reference}"
        )));
    }

    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            _ => {
                return Err(CliError::Other(format!(
                    "model dependency reference must stay inside the staged model directory: {reference}"
                )));
            }
        }
    }
    if out.as_os_str().is_empty() {
        Err(CliError::Other(
            "model dependency reference cannot be empty".to_string(),
        ))
    } else {
        Ok(out)
    }
}

fn copy_if_different(source: &Path, destination: &Path) -> Result<(), CliError> {
    match std::fs::symlink_metadata(destination) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(CliError::Other(format!(
                    "staged model path must not be a symlink: {}",
                    destination.display()
                )));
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
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn reject_symlinked_staging_path(root: &Path, path: &Path) -> Result<(), CliError> {
    let relative = path.strip_prefix(root).map_err(|_| {
        CliError::Other(format!(
            "staged model path is outside the project directory: {}",
            path.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    reject_symlink(&current)?;
    for component in relative.components() {
        current.push(component.as_os_str());
        reject_symlink(&current)?;
    }
    Ok(())
}

fn reject_symlink(path: &Path) -> Result<(), CliError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(CliError::Other(format!(
            "staged model path must not traverse a symlink: {}",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn model_import_settings(
    defaults: &ImporterSettings,
    textures: &BTreeMap<String, String>,
) -> Result<ImporterSettings, CliError> {
    let mut values = defaults.values().clone();
    values.insert(
        "textures".to_string(),
        ImporterSettingValue::Table(
            textures
                .iter()
                .map(|(reference, asset_key)| {
                    (
                        reference.clone(),
                        ImporterSettingValue::String(asset_key.clone()),
                    )
                })
                .collect(),
        ),
    );
    ImporterSettings::new(values)
        .map_err(AssetRegistryError::from)
        .map_err(CliError::from)
}

#[cfg(test)]
#[path = "tests/import_model/mod.rs"]
mod tests;
