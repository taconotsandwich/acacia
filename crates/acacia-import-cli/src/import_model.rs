//! Standalone `import-model` CLI subcommand.
//!
//! Stages an *external* model source (a `.fbx`, `.gltf`, `.glb`, or `.obj` file
//! living outside the project) plus everything it references into the project's
//! `assets/imported/` directory, rewrites the import-settings sidecar so the
//! staged texture paths resolve, then triggers import.
//!
//! The staging core is format-agnostic: each format crate's shared discovery
//! (`fbx_model_input_files` / `gltf_model_input_files` / `obj_model_input_files`)
//! surfaces the external files the importer reads (buffers, material libraries,
//! textures); those plus any `*_texture` reference in the settings sidecar are
//! copied next to the staged source, and the `[textures]` map is rewritten to
//! point the model's original references at the staged copies.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use acacia_asset::{project_import_cache_dir, AssetKey};
use acacia_core::AssetId;
use acacia_import::{project_importer_registry, HostPluginRole};
use acacia_project::manifest::ProjectManifest;

use crate::error::ImportCliError as CliError;

/// A model source format `import-model` can stage. Selects the sidecar
/// extension and the format crate's discovery entry point.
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
        Some(match ext.to_ascii_lowercase().as_str() {
            "fbx" => Self::Fbx,
            "gltf" => Self::Gltf,
            "glb" => Self::Glb,
            "obj" => Self::Obj,
            _ => return None,
        })
    }

    /// The import-settings sidecar path for a source in this format
    /// (`.fbximport` / `.gltfimport` / `.objimport`).
    fn sidecar_path(self, source: &Path) -> PathBuf {
        match self {
            Self::Fbx => acacia_fbx::fbx_import_settings_path(source),
            Self::Obj => acacia_obj::obj_import_settings_path(source),
            Self::Gltf | Self::Glb => acacia_gltf::gltf_import_settings_path(source),
        }
    }

    /// The external files this source references (buffers, material libraries,
    /// textures), resolved to filesystem paths via the format crate's shared
    /// discovery so the CLI never re-derives what the importer already reads.
    /// The sidecar the discovery also lists is dropped here: it is staged
    /// separately, next to the source.
    fn referenced_files(self, source: &Path) -> Vec<PathBuf> {
        let sidecar = self.sidecar_path(source);
        let inputs = match self {
            Self::Fbx => acacia_fbx::fbx_model_input_files(source),
            Self::Obj => acacia_obj::obj_model_input_files(source),
            Self::Gltf | Self::Glb => acacia_gltf::gltf_model_input_files(source),
        };
        inputs.into_iter().filter(|path| path != &sidecar).collect()
    }
}

/// A single referenced external file: the reference string as the model names it
/// (used for the staged destination and the `[textures]` remap key) paired with
/// the filesystem path to copy from.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ModelReference {
    reference: String,
    source_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedSidecar {
    pub reference: String,
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportModelReport {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub asset_id: AssetId,
    pub staged_sidecars: Vec<StagedSidecar>,
    pub missing_sidecars: Vec<String>,
    pub imported_sidecar_ids: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedModel {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub staged_sidecars: Vec<StagedSidecar>,
    pub missing_sidecars: Vec<String>,
}

pub fn cmd_import_model(
    project_dir: &Path,
    source_path: &Path,
) -> Result<ImportModelReport, CliError> {
    let staged = stage_external_model(project_dir, source_path)?;
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_import_cache_dir(project_dir);
    std::fs::create_dir_all(&cache_dir)?;
    let manifest = ProjectManifest::load(project_dir)?;
    let engine_packages = manifest.resolve_engine_packages()?;

    let mut pipeline = project_importer_registry(
        project_dir,
        &manifest,
        Default::default(),
        HostPluginRole::Client,
        |package| engine_packages.contains(package),
    )
    .map_err(|error| CliError::Other(error.to_string()))?
    .into_pipeline(&asset_dir, &cache_dir);
    pipeline.load_state()?;

    let mut imported_sidecar_ids = Vec::new();
    let mut imported_textures = BTreeMap::new();
    for sidecar in &staged.staged_sidecars {
        if supported_texture_extension(&sidecar.staged_path) {
            let outcome = pipeline.import_file_force(&sidecar.staged_path)?;
            imported_sidecar_ids.push(outcome.asset_id);
            let staged_relative_path =
                sidecar.staged_path.strip_prefix(&asset_dir).map_err(|_| {
                    CliError::Other(format!(
                        "staged texture is outside the project asset directory: {}",
                        sidecar.staged_path.display()
                    ))
                })?;
            let staged_reference = staged_relative_path.to_string_lossy().replace('\\', "/");
            let staged_key = AssetKey::project(&staged_reference).map_err(|error| {
                CliError::Other(format!(
                    "failed to author staged texture reference '{staged_reference}': {error}"
                ))
            })?;
            imported_textures.insert(sidecar.reference.clone(), staged_key.to_string());
        }
    }
    write_model_import_settings(&staged.staged_path, &imported_textures)?;
    let asset_id = pipeline.import_file_force(&staged.staged_path)?.asset_id;
    pipeline.save_state()?;

    Ok(ImportModelReport {
        source_path: staged.source_path,
        staged_path: staged.staged_path,
        asset_id,
        staged_sidecars: staged.staged_sidecars,
        missing_sidecars: staged.missing_sidecars,
        imported_sidecar_ids,
    })
}

pub fn stage_external_model(
    project_dir: &Path,
    source_path: &Path,
) -> Result<StagedModel, CliError> {
    if !source_path.exists() {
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
    let source_dir = source_path.parent().ok_or_else(|| {
        CliError::Other(format!(
            "model source has no parent directory: {}",
            source_path.display()
        ))
    })?;

    let mut references = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    // Format-native references carry a resolved source path, so out-of-tree
    // (absolute / `..`) files stage from their real location rather than being
    // re-resolved against the source directory.
    for file in format.referenced_files(&source_path) {
        let reference = reference_for(source_dir, &file);
        if !reference.is_empty() && seen.insert(reference.clone()) {
            references.push(ModelReference {
                reference,
                source_path: file,
            });
        }
    }
    // Settings-sidecar `*_texture` references may name textures the model itself
    // does not (material overrides), so union them in, resolved against the
    // source directory.
    for reference in model_import_settings_texture_references(&format.sidecar_path(&source_path))? {
        if seen.insert(reference.clone()) {
            let source = source_sidecar_path(source_dir, &reference);
            references.push(ModelReference {
                reference,
                source_path: source,
            });
        }
    }

    stage_external_model_with_references(project_dir, format, &source_path, &references)
}

fn stage_external_model_with_references(
    project_dir: &Path,
    format: ModelFormat,
    source_path: &Path,
    references: &[ModelReference],
) -> Result<StagedModel, CliError> {
    let source_name = source_path.file_name().ok_or_else(|| {
        CliError::Other(format!(
            "model source has no file name: {}",
            source_path.display()
        ))
    })?;
    let stem = source_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("model");
    let stage_dir = project_dir
        .join("assets")
        .join("imported")
        .join(sanitize_import_folder(stem));
    std::fs::create_dir_all(&stage_dir)?;

    let staged_path = stage_dir.join(source_name);
    copy_if_different(source_path, &staged_path)?;
    let source_settings = format.sidecar_path(source_path);
    if source_settings.exists() {
        let staged_settings = format.sidecar_path(&staged_path);
        copy_if_different(&source_settings, &staged_settings)?;
    }

    let mut staged_sidecars = Vec::new();
    let mut missing_sidecars = Vec::new();
    for ModelReference {
        reference,
        source_path: candidate,
    } in references
    {
        if !candidate.exists() {
            missing_sidecars.push(reference.clone());
            continue;
        }

        let destination = sidecar_destination_path(&stage_dir, reference, candidate)?;
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let canonical_candidate = candidate.canonicalize()?;
        copy_if_different(&canonical_candidate, &destination)?;
        staged_sidecars.push(StagedSidecar {
            reference: reference.clone(),
            source_path: canonical_candidate,
            staged_path: destination,
        });
    }

    Ok(StagedModel {
        source_path: source_path.to_path_buf(),
        staged_path,
        staged_sidecars,
        missing_sidecars,
    })
}

/// Reconstruct the source-relative reference string for a discovered file, as
/// the model names it, so it round-trips through the staged destination and the
/// `[textures]` remap. Files outside the source directory fall back to their
/// bare file name, which the importer's file-name texture fallback resolves.
fn reference_for(source_dir: &Path, file: &Path) -> String {
    if let Ok(relative) = file.strip_prefix(source_dir) {
        return relative.to_string_lossy().replace('\\', "/");
    }
    file.file_name()
        .map(|name| name.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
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

fn source_sidecar_path(source_dir: &Path, reference: &str) -> PathBuf {
    let path = Path::new(reference);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        source_dir.join(path)
    }
}

fn sidecar_destination_path(
    stage_dir: &Path,
    reference: &str,
    source_path: &Path,
) -> Result<PathBuf, CliError> {
    if let Some(relative) = safe_relative_sidecar_path(reference) {
        return Ok(stage_dir.join(relative));
    }
    let file_name = source_path.file_name().ok_or_else(|| {
        CliError::Other(format!(
            "referenced sidecar has no file name: {}",
            source_path.display()
        ))
    })?;
    Ok(stage_dir.join(file_name))
}

fn safe_relative_sidecar_path(reference: &str) -> Option<PathBuf> {
    let path = Path::new(reference);
    if path.is_absolute() {
        return None;
    }

    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => out.push(part),
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn copy_if_different(source: &Path, destination: &Path) -> Result<(), CliError> {
    if let Ok(existing_destination) = destination.canonicalize() {
        if existing_destination == source {
            return Ok(());
        }
    }
    std::fs::copy(source, destination)?;
    Ok(())
}

fn supported_texture_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "tga"
                    | "bmp"
                    | "hdr"
                    | "exr"
                    | "webp"
                    | "gif"
                    | "tif"
                    | "tiff"
            )
        })
        .unwrap_or(false)
}

fn model_import_settings_texture_references(path: &Path) -> Result<Vec<String>, CliError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path)?;
    let root = toml::from_str::<toml::Value>(&text).map_err(|err| {
        CliError::Other(format!(
            "failed to parse model import settings {}: {err}",
            path.display()
        ))
    })?;
    let mut references = Vec::new();
    collect_model_import_settings_texture_references(&root, &mut references);
    references.sort();
    references.dedup();
    Ok(references)
}

fn collect_model_import_settings_texture_references(value: &toml::Value, out: &mut Vec<String>) {
    let Some(table) = value.as_table() else {
        return;
    };
    for (key, value) in table {
        match value {
            toml::Value::String(reference) => {
                if key.ends_with("_texture") || key == "texture" {
                    push_external_texture_reference(out, reference);
                }
            }
            toml::Value::Table(_) => collect_model_import_settings_texture_references(value, out),
            _ => {}
        }
    }
}

fn push_external_texture_reference(out: &mut Vec<String>, reference: &str) {
    let reference = reference.trim();
    if reference.is_empty()
        || AssetId::from_str(reference).is_ok()
        || reference.contains("://")
        || Path::new(reference).is_absolute()
    {
        return;
    }
    out.push(reference.replace('\\', "/"));
}

fn write_model_import_settings(
    staged_model_path: &Path,
    textures: &BTreeMap<String, String>,
) -> Result<(), CliError> {
    let format = ModelFormat::from_path(staged_model_path).ok_or_else(|| {
        CliError::Other(format!(
            "cannot determine model format for staged path: {}",
            staged_model_path.display()
        ))
    })?;
    let path = format.sidecar_path(staged_model_path);
    let mut root = if path.exists() {
        let existing = std::fs::read_to_string(&path)?;
        toml::from_str::<toml::Value>(&existing)
            .map_err(|err| {
                CliError::Other(format!(
                    "failed to parse existing model import settings {}: {err}",
                    path.display()
                ))
            })?
            .as_table()
            .cloned()
            .unwrap_or_default()
    } else {
        toml::map::Map::new()
    };

    let mut texture_table = root
        .remove("textures")
        .and_then(|value| value.as_table().cloned())
        .unwrap_or_default();
    texture_table.extend(
        textures
            .iter()
            .map(|(reference, asset_id)| (reference.clone(), toml::Value::String(asset_id.clone())))
            .collect::<toml::map::Map<_, _>>(),
    );
    root.insert("textures".to_string(), toml::Value::Table(texture_table));

    let text = toml::to_string_pretty(&toml::Value::Table(root))
        .map_err(|err| CliError::Other(format!("failed to write model import settings: {err}")))?;
    std::fs::write(path, text)?;
    Ok(())
}

include!("import_model/tests.rs");
