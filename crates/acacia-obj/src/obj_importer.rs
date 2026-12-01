//! The OBJ [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! ufbx parses Wavefront `.obj` geometry natively, but an in-memory load does
//! not read the companion `.mtl` material library or the external image files
//! its maps (`map_Kd`, ...) name. This importer resolves those the way the glTF
//! frontend resolves external URIs: it reads the `.mtl` files named by the
//! `.obj`'s `mtllib` statements and feeds them to ufbx via
//! `obj_mtl_data`, then resolves and reads each referenced texture image and
//! hands the bytes to the shared `acacia-ufbx` frontend so they embed exactly
//! like a glTF external image. Every resolved file is registered as an import input so
//! editing it triggers a reimport. All asset-shaping logic lives in the shared
//! crate; the scene -> [`ModelDocument`](acacia_model_import::ModelDocument)
//! mapping is the same code path the FBX importer uses.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    ImportValidateSettingsRequest, Importer, ImporterMetadata,
};
use acacia_import_core::canonical_source_input;
use acacia_model_import::{
    ModelImportCapabilities, ModelSourceDependency, PassthroughEncoder, ResolvedModelImportSettings, TextureEncoder,
    analyze_model_dependencies, canonical_model_texture_reference, decode_model_import_settings, emit_model,
    unique_dependency_paths, validate_model_settings,
};

use acacia_ufbx::{
    build_document, load_external_texture_files, load_scene, resolve_external_texture_sources, resolve_relative,
};

/// Typed-payload importer algorithm identity for OBJ.
pub const OBJ_IMPORTER_ALGORITHM: &str = concat!("typed-payload-", acacia_model_import::model_import_algorithm!());

#[must_use]
pub const fn model_import_capabilities() -> ModelImportCapabilities {
    ModelImportCapabilities::obj(cfg!(feature = "mesh"))
}

/// Imports Wavefront `.obj` models (with their `.mtl` material library) into the
/// Acacia asset set.
pub struct ObjImporter;

impl ObjImporter {
    /// Import the OBJ at `ctx.source_path()`, encoding textures through
    /// `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (bytes written verbatim); the asset pipeline
    /// injects an ATEX encoder so a model's textures are compressed like
    /// standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        let asset_root = Path::new(ctx.asset_root());
        let source = canonical_source_input(
            Path::new(ctx.source_path()),
            asset_root,
            "model asset root",
            "OBJ source",
        )?;
        let raw = decode_model_import_settings(ctx.settings(), model_import_capabilities())?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let mtl_paths = material_library_paths(&source, &bytes, asset_root)?;
        let mtl_data = read_material_library(&mtl_paths, asset_root)?;
        let scene = load_scene(&bytes, resolved.scale, Some(&source), Some(mtl_data), "OBJ")?;

        let texture_sources =
            resolve_external_texture_sources(&scene, source.parent(), "OBJ", true, |candidate, kind| {
                canonical_source_input(candidate, asset_root, "model asset root", kind)
            })?;
        let external = load_external_texture_files(&texture_sources, "OBJ")?;
        let document = build_document(&scene, &resolved, "obj-import", &external)?;

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for ObjImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "obj",
            OBJ_IMPORTER_ALGORITHM,
            "acacia-import-obj",
            ["obj"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(model_import_capabilities())
    }

    fn validate_settings(&self, request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        validate_model_settings(request, model_import_capabilities())
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        analyze_model_dependencies(
            &self.metadata().algorithm_version,
            request,
            model_import_capabilities(),
            model_input_files,
        )
    }
}

/// Every external file an OBJ import depends on, resolved to filesystem paths:
/// the `.mtl` libraries the `.obj` names and the texture images those `.mtl`
/// maps reference. Shared by [`ObjImporter::import_with_encoder`] and
/// [`ObjImporter::analyze`] so the two never disagree about what the import
/// reads.
///
/// Texture discovery needs a full ufbx parse fed the `.mtl` data (ufbx reads
/// neither the material library nor its images during an in-memory load, and
/// these bindings expose no geometry-skipping load flag). ufbx is fast, but note
/// this runs on every discovery/stale pass, not just on reimport.
pub fn model_input_files(source: &Path, asset_root: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(unique_dependency_paths(model_dependencies(source, asset_root)?))
}

pub fn model_dependencies(source: &Path, asset_root: &Path) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    let source = canonical_source_input(source, asset_root, "model asset root", "OBJ source")?;
    let bytes = fs::read(&source)?;
    let mut dependencies = material_library_dependencies(&source, &bytes, asset_root)?;
    let mtl_paths = dependencies
        .iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<Vec<_>>();
    let mtl_data = read_material_library(&mtl_paths, asset_root)?;
    let scene = load_scene(&bytes, 1.0, Some(&source), Some(mtl_data), "OBJ")?;
    let texture_sources = resolve_external_texture_sources(&scene, source.parent(), "OBJ", true, |candidate, kind| {
        canonical_source_input(candidate, asset_root, "model asset root", kind)
    })?;
    dependencies.extend(
        texture_sources
            .into_iter()
            .map(|source| ModelSourceDependency::texture(source.reference, source.path)),
    );
    Ok(dependencies)
}

fn material_library_paths(
    source: &Path,
    obj_bytes: &[u8],
    asset_root: &Path,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(unique_dependency_paths(material_library_dependencies(
        source, obj_bytes, asset_root,
    )?))
}

fn material_library_dependencies(
    source: &Path,
    obj_bytes: &[u8],
    asset_root: &Path,
) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    let base = source.parent();
    let mut dependencies = Vec::new();
    for reference in referenced_mtl_files(obj_bytes) {
        let canonical_reference = canonical_model_texture_reference(&reference);
        let candidate = resolve_relative(base, &canonical_reference).ok_or_else(|| {
            AssetRegistryError::Import(format!("OBJ material library has no source directory: {reference}"))
        })?;
        let kind = format!("OBJ material library '{reference}'");
        let path = canonical_source_input(&candidate, asset_root, "model asset root", &kind)?;
        if !dependencies.iter().any(|dependency: &ModelSourceDependency| {
            dependency.reference() == canonical_reference && dependency.source_path() == path.as_path()
        }) {
            dependencies.push(ModelSourceDependency::auxiliary(canonical_reference, path));
        }
    }
    Ok(dependencies)
}

fn read_material_library(mtl_paths: &[PathBuf], asset_root: &Path) -> Result<Vec<u8>, AssetRegistryError> {
    let mut data = Vec::new();
    for path in mtl_paths {
        let canonical = canonical_source_input(path, asset_root, "model asset root", "OBJ material library")?;
        let bytes = fs::read(&canonical).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to read OBJ material library '{}': {error}",
                canonical.display()
            ))
        })?;
        if !data.is_empty() {
            data.push(b'\n');
        }
        data.extend_from_slice(&bytes);
    }
    Ok(data)
}

/// The material-library file names an OBJ declares via `mtllib` statements, in
/// declaration order and de-duplicated. A `mtllib` line may list several files.
fn referenced_mtl_files(obj_bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(obj_bytes);
    let mut files = Vec::new();
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        if tokens.next() != Some("mtllib") {
            continue;
        }
        for name in tokens {
            if !files.iter().any(|existing| existing == name) {
                files.push(name.to_string());
            }
        }
    }
    files
}

#[cfg(test)]
#[path = "tests/obj_importer/mod.rs"]
mod tests;
