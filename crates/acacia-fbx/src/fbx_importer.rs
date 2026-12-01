//! The FBX [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! `import` decodes the request's validated catalog settings, resolves them
//! against the project, loads the source with ufbx (normalizing axes, units, and
//! geometry transforms), translates the scene into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via
//! [`acacia_ufbx::build_document`], and hands it to the shared
//! [`emit_model`] emitter. All asset-shaping logic lives in the shared crate; all
//! ufbx-specific decisions live in `acacia-ufbx`.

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

use acacia_ufbx::{build_document, load_external_texture_files, load_scene, resolve_external_texture_sources};

/// Typed-payload algorithms distinguish the asset shape emitted with animation.
pub const FBX_IMPORTER_STATIC_ALGORITHM: &str =
    concat!("typed-payload-static-", acacia_model_import::model_import_algorithm!());
pub const FBX_IMPORTER_ANIMATED_ALGORITHM: &str = concat!(
    "typed-payload-acaciadata-animation-",
    acacia_model_import::model_import_algorithm!()
);

#[must_use]
pub const fn model_import_capabilities(animation_enabled: bool) -> ModelImportCapabilities {
    ModelImportCapabilities::fbx(animation_enabled && cfg!(feature = "animation"), cfg!(feature = "mesh"))
}

/// Imports `.fbx` models (all versions and both ASCII and binary encodings, via
/// ufbx) into the Acacia asset set.
pub struct FbxImporter;

impl FbxImporter {
    /// Import the FBX at `ctx.source_path()`, encoding embedded textures through
    /// `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (embedded bytes written verbatim); the asset
    /// pipeline injects an ATEX encoder so embedded textures are compressed
    /// like standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder_and_animation(ctx, texture_encoder, cfg!(feature = "animation"))
    }

    pub fn import_with_encoder_and_animation(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
        animation_enabled: bool,
    ) -> Result<ImportResult, AssetRegistryError> {
        let asset_root = Path::new(ctx.asset_root());
        let source = canonical_source_input(
            Path::new(ctx.source_path()),
            asset_root,
            "model asset root",
            "FBX source",
        )?;
        let capabilities = model_import_capabilities(animation_enabled);
        let raw = decode_model_import_settings(ctx.settings(), capabilities)?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let scene = load_scene(&bytes, resolved.scale, None, None, "FBX")?;
        let texture_sources =
            resolve_external_texture_sources(&scene, source.parent(), "FBX", false, |candidate, kind| {
                canonical_source_input(candidate, asset_root, "model asset root", kind)
            })?;
        let external = load_external_texture_files(&texture_sources, "FBX")?;
        let document = build_document(&scene, &resolved, "fbx-import", &external)?;

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for FbxImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fbx",
            if cfg!(feature = "animation") {
                FBX_IMPORTER_ANIMATED_ALGORITHM
            } else {
                FBX_IMPORTER_STATIC_ALGORITHM
            },
            "acacia-import-fbx",
            ["fbx"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
    }

    fn validate_settings(&self, request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        validate_model_settings(request, model_import_capabilities(true))
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        self.analyze_with_animation(request, true)
    }
}

impl FbxImporter {
    pub fn analyze_with_animation(
        &self,
        request: &ImportAnalyzeRequest,
        animation_enabled: bool,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        analyze_model_dependencies(
            &self.metadata().algorithm_version,
            request,
            model_import_capabilities(animation_enabled),
            model_input_files,
        )
    }
}

/// Every external file an FBX import depends on, resolved to filesystem paths:
/// each external texture the scene references (ufbx-embedded textures carry no
/// external file and are excluded). Shared by
/// [`FbxImporter::import_with_encoder`] and [`FbxImporter::analyze`] so the
/// registered input set never drifts from what the import reads.
///
/// Texture discovery parses only the primary FBX bytes. External paths are
/// confined and declared without reading their contents during analysis.
pub fn model_input_files(source: &Path, asset_root: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(unique_dependency_paths(model_dependencies(source, asset_root)?))
}

pub fn model_dependencies(source: &Path, asset_root: &Path) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    let source = canonical_source_input(source, asset_root, "model asset root", "FBX source")?;
    let bytes = fs::read(&source)?;
    let scene = load_scene(&bytes, 1.0, None, None, "FBX")?;
    let texture_sources =
        resolve_external_texture_sources(&scene, source.parent(), "FBX", false, |candidate, kind| {
            canonical_source_input(candidate, asset_root, "model asset root", kind)
        })?;
    Ok(texture_sources
        .into_iter()
        .map(|source| ModelSourceDependency::texture(canonical_model_texture_reference(&source.reference), source.path))
        .collect())
}

#[cfg(test)]
#[path = "tests/fbx_importer/mod.rs"]
mod tests;
