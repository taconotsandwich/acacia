//! The glTF [`Importer`]: a thin frontend over the shared model IR.
//!
//! `import` decodes the request's validated catalog settings, resolves them
//! against the project, parses the source with the `gltf` crate while keeping
//! raw-encoded image bytes intact, translates the document into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via [`crate::frontend`],
//! and hands it to the shared [`emit_model`] emitter. All asset-shaping logic
//! lives in the shared crate; all glTF-specific decisions live in
//! [`crate::frontend`]. The same emitter backs the FBX importer, so both formats
//! produce identical asset structures.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::frontend;
use crate::local_inputs::{load_gltf_inputs, resolve_gltf_dependencies};
use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};
use acacia_model_import::{
    ModelImportCapabilities, ModelSourceDependency, PassthroughEncoder,
    ResolvedModelImportSettings, TextureEncoder, decode_model_import_settings, emit_model,
};

/// Typed-payload algorithms distinguish the asset shape emitted with animation.
pub const GLTF_IMPORTER_STATIC_ALGORITHM: &str = concat!(
    "typed-payload-static-",
    acacia_model_import::model_import_algorithm!()
);
pub const GLTF_IMPORTER_ANIMATED_ALGORITHM: &str = concat!(
    "typed-payload-acaciadata-animation-",
    acacia_model_import::model_import_algorithm!()
);

#[must_use]
pub const fn model_import_capabilities(animation_enabled: bool) -> ModelImportCapabilities {
    ModelImportCapabilities::gltf(
        animation_enabled && cfg!(feature = "animation"),
        cfg!(feature = "mesh"),
    )
}

/// Imports `.gltf` and `.glb` models (glTF 2.0, text and binary) into the
/// Acacia asset set.
pub struct GltfImporter;

impl GltfImporter {
    /// Import the glTF/GLB at `ctx.source_path()`, encoding embedded textures
    /// through `texture_encoder`. The [`Importer`] impl defaults to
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
        let source = PathBuf::from(ctx.source_path());
        let capabilities = model_import_capabilities(animation_enabled);
        let raw = decode_model_import_settings(ctx.settings(), capabilities)?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let loaded = load_gltf_inputs(&source, Path::new(ctx.asset_root()))?;
        let doc =
            frontend::build_document(&loaded.document, &loaded.buffers, &loaded.images, &resolved)?;

        // A hard error is reserved for the case where the only geometry is
        // behind a mesh-compression extension the pipeline requires but cannot
        // decode -- otherwise unsupported primitives are diagnosed and skipped.
        if doc.meshes.is_empty()
            && loaded.document.meshes().count() > 0
            && requires_unsupported_compression(&loaded.document)
        {
            return Err(AssetRegistryError::Import(
                "glTF requires a mesh-compression extension (Draco or meshopt) that Acacia \
                 cannot decode, and no uncompressed geometry is available"
                    .to_string(),
            ));
        }

        emit_model(ctx, &doc, &raw, texture_encoder)
    }
}

impl Importer for GltfImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "gltf",
            if cfg!(feature = "animation") {
                GLTF_IMPORTER_ANIMATED_ALGORITHM
            } else {
                GLTF_IMPORTER_STATIC_ALGORITHM
            },
            "acacia-import-gltf",
            ["gltf", "glb"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(model_import_capabilities(true))
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        decode_model_import_settings(&request.settings, model_import_capabilities(true))?;
        Ok(())
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        self.analyze_with_animation(request, true)
    }
}

impl GltfImporter {
    pub fn analyze_with_animation(
        &self,
        request: &ImportAnalyzeRequest,
        animation_enabled: bool,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings = decode_model_import_settings(
            request.settings(),
            model_import_capabilities(animation_enabled),
        )?;
        let source = Path::new(request.source_path());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(model_input_files(source, Path::new(request.asset_root()))?)?
            .with_resolved_asset_references(request, settings.asset_references())?)
    }
}

/// Every external file a glTF import depends on, resolved to filesystem paths:
/// each external buffer URI and each external image URI. Data URIs name no
/// local file. Unsupported URI schemes and missing local files are rejected.
/// Shared by
/// [`GltfImporter::import_with_encoder`] and [`GltfImporter::analyze`]
/// so the registered input set never drifts from what the import reads.
///
pub fn model_input_files(
    source: &Path,
    asset_root: &Path,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(model_dependencies(source, asset_root)?
        .into_iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

pub fn model_dependencies(
    source: &Path,
    asset_root: &Path,
) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    resolve_gltf_dependencies(source, asset_root)
}

fn requires_unsupported_compression(document: &gltf::Document) -> bool {
    document
        .extensions_required()
        .any(|ext| ext == "KHR_draco_mesh_compression" || ext == "EXT_meshopt_compression")
}

#[cfg(test)]
#[path = "tests/gltf_importer/mod.rs"]
mod tests;
