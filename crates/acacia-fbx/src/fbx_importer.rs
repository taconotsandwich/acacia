//! The FBX [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! `import` decodes the request's validated catalog settings, resolves them
//! against the project, loads the source with ufbx (normalizing axes, units, and
//! geometry transforms), translates the scene into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via
//! [`acacia_ufbx::build_document`], and hands it to the shared
//! [`emit_model`] emitter. All asset-shaping logic lives in the shared crate; all
//! ufbx-specific decisions live in `acacia-ufbx`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};
use acacia_model_import::{
    canonical_model_source_input, canonical_model_texture_reference, decode_model_import_settings,
    emit_model, ModelImportCapabilities, ModelSourceDependency, PassthroughEncoder,
    ResolvedModelImportSettings, TextureEncoder,
};

use acacia_ufbx::{build_document, resolve_relative, ExternalTexture, ExternalTextures};

/// Typed-payload algorithms distinguish the asset shape emitted with animation.
pub const FBX_IMPORTER_STATIC_ALGORITHM: &str = concat!(
    "typed-payload-static-",
    acacia_model_import::model_import_algorithm!()
);
pub const FBX_IMPORTER_ANIMATED_ALGORITHM: &str = concat!(
    "typed-payload-acaciadata-animation-",
    acacia_model_import::model_import_algorithm!()
);

#[must_use]
pub const fn model_import_capabilities(animation_enabled: bool) -> ModelImportCapabilities {
    ModelImportCapabilities::fbx(
        animation_enabled && cfg!(feature = "animation"),
        cfg!(feature = "mesh"),
    )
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
        let source =
            canonical_model_source_input(Path::new(ctx.source_path()), asset_root, "FBX source")?;
        let capabilities = model_import_capabilities(animation_enabled);
        let raw = decode_model_import_settings(ctx.settings(), capabilities)?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let scene = load_scene(&bytes, resolved.scale)?;
        let texture_sources =
            resolve_external_texture_sources(&scene, source.parent(), asset_root)?;
        let external = load_external_textures(&texture_sources)?;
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

impl FbxImporter {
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

/// Every external file an FBX import depends on, resolved to filesystem paths:
/// each external texture the scene references (ufbx-embedded textures carry no
/// external file and are excluded). Shared by
/// [`FbxImporter::import_with_encoder`] and [`FbxImporter::analyze`] so the
/// registered input set never drifts from what the import reads.
///
/// Texture discovery parses only the primary FBX bytes. External paths are
/// confined and declared without reading their contents during analysis.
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
    let source = canonical_model_source_input(source, asset_root, "FBX source")?;
    let bytes = fs::read(&source)?;
    let scene = load_scene(&bytes, 1.0)?;
    Ok(
        resolve_external_texture_sources(&scene, source.parent(), asset_root)?
            .into_iter()
            .map(|source| {
                ModelSourceDependency::texture(
                    canonical_model_texture_reference(&source.reference),
                    source.path,
                )
            })
            .collect(),
    )
}

struct ExternalTextureSource {
    element_id: u32,
    reference: String,
    path: PathBuf,
}

fn resolve_external_texture_sources(
    scene: &ufbx::Scene,
    base: Option<&Path>,
    asset_root: &Path,
) -> Result<Vec<ExternalTextureSource>, AssetRegistryError> {
    let mut sources = Vec::new();
    for texture in &scene.textures {
        if !texture.content.is_empty() {
            continue;
        }
        let relative = texture.relative_filename.as_ref();
        let reference = if relative.trim().is_empty() {
            texture.filename.as_ref()
        } else {
            relative
        };
        if reference.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "FBX texture {} has no usable external file reference",
                texture.element.element_id
            )));
        }
        let candidate = resolve_relative(base, reference).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "FBX texture reference has no source directory: {reference}"
            ))
        })?;
        let path = canonical_model_source_input(
            &candidate,
            asset_root,
            &format!("FBX texture `{reference}`"),
        )?;
        sources.push(ExternalTextureSource {
            element_id: texture.element.element_id,
            reference: reference.to_owned(),
            path,
        });
    }
    Ok(sources)
}

fn load_external_textures(
    sources: &[ExternalTextureSource],
) -> Result<ExternalTextures, AssetRegistryError> {
    let mut textures = ExternalTextures::new();
    for source in sources {
        let bytes = fs::read(&source.path).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to read FBX texture '{}' at '{}': {error}",
                source.reference,
                source.path.display()
            ))
        })?;
        if bytes.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "FBX texture '{}' at '{}' is empty",
                source.reference,
                source.path.display()
            )));
        }
        let suggested_name = source
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        textures.insert(
            source.element_id,
            ExternalTexture {
                bytes,
                suggested_name,
            },
        );
    }
    Ok(textures)
}

/// Load an FBX buffer with the engine's normalization options.
///
/// `target_axes` is right-handed Y-up (right = +X, up = +Y, front = +Z), which
/// matches the engine's node-forward = local +Z convention. `AdjustTransforms`
/// bakes the axis/unit conversion into node transforms and leaves geometry in
/// its original object space; `HelperNodes` resolves non-trivial geometry
/// transforms into explicit child nodes; missing normals are generated so every
/// mesh has a shading normal. `target_unit_meters = 1 / scale` reproduces the
/// previous importer's `unit_scale * scale` multiplier.
fn load_scene(bytes: &[u8], scale: f32) -> Result<ufbx::SceneRoot, AssetRegistryError> {
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0 / scale as f64,
        space_conversion: ufbx::SpaceConversion::AdjustTransforms,
        geometry_transform_handling: ufbx::GeometryTransformHandling::HelperNodes,
        generate_missing_normals: true,
        ..Default::default()
    };
    ufbx::load_memory(bytes, opts)
        .map_err(|err| AssetRegistryError::Import(format!("FBX parse error: {err:?}")))
}

#[cfg(test)]
mod tests {
    use super::{FBX_IMPORTER_ANIMATED_ALGORITHM, FBX_IMPORTER_STATIC_ALGORITHM};

    #[test]
    fn importer_algorithm_identity_tracks_shared_writer() {
        assert_eq!(
            [
                FBX_IMPORTER_STATIC_ALGORITHM,
                FBX_IMPORTER_ANIMATED_ALGORITHM,
            ],
            [
                "typed-payload-static-emit12",
                "typed-payload-acaciadata-animation-emit12",
            ],
            "changing the shared model-import writer REQUIRES bumping \
             MODEL_IMPORT_ALGORITHM because the constant is the import cache's invalidation key"
        );
    }
}
