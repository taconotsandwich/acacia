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
    canonical_model_texture_reference, decode_model_import_settings, emit_model,
    ModelImportCapabilities, ModelSourceDependency, PassthroughEncoder,
    ResolvedModelImportSettings, TextureEncoder,
};

use acacia_ufbx::{build_document, resolve_relative, ExternalTexture, ExternalTextures};

/// V1 importer fingerprints distinguish the asset shape emitted with animation.
pub const FBX_IMPORTER_STATIC_V1: &str = "v1-static";
pub const FBX_IMPORTER_ANIMATED_V1: &str = "v1-animation";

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
        let source = PathBuf::from(ctx.source_path());
        let capabilities = model_import_capabilities(animation_enabled);
        let raw = decode_model_import_settings(ctx.settings(), capabilities)?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let scene = load_scene(&bytes, resolved.scale)?;
        let external = load_external_textures(&scene, source.parent())?.textures;
        let document = build_document(&scene, &resolved, "fbx-import", &external)?;

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for FbxImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fbx",
            if cfg!(feature = "animation") {
                FBX_IMPORTER_ANIMATED_V1
            } else {
                FBX_IMPORTER_STATIC_V1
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

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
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
            .with_fingerprint_inputs(model_input_files(source)?)?
            .with_resolved_asset_references(request, settings.asset_references())?)
    }
}

/// Every external file an FBX import depends on, resolved to filesystem paths:
/// each external texture the scene references (ufbx-embedded textures carry no
/// external file and are excluded). Shared by
/// [`FbxImporter::import_with_encoder`] and [`FbxImporter::analyze`] so the
/// registered input set never drifts from what the import reads.
///
/// Texture discovery needs a full ufbx parse, so this runs on every
/// discovery/stale pass, not just on reimport. An external texture without a
/// usable path, or whose file cannot be read, is rejected.
pub fn model_input_files(source: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(model_dependencies(source)?
        .into_iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

pub fn model_dependencies(source: &Path) -> Result<Vec<ModelSourceDependency>, AssetRegistryError> {
    let bytes = fs::read(source)?;
    let scene = load_scene(&bytes, 1.0)?;
    Ok(load_external_textures(&scene, source.parent())?.dependencies)
}

struct LoadedExternalTextures {
    textures: ExternalTextures,
    dependencies: Vec<ModelSourceDependency>,
}

fn load_external_textures(
    scene: &ufbx::Scene,
    base: Option<&Path>,
) -> Result<LoadedExternalTextures, AssetRegistryError> {
    let mut textures = ExternalTextures::new();
    let mut dependencies = Vec::new();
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
        let path = fs::canonicalize(&candidate).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to resolve FBX texture '{reference}' at '{}': {error}",
                candidate.display()
            ))
        })?;
        let bytes = fs::read(&path).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to read FBX texture '{reference}' at '{}': {error}",
                path.display()
            ))
        })?;
        if bytes.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "FBX texture '{reference}' at '{}' is empty",
                path.display()
            )));
        }
        let suggested_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        dependencies.push(ModelSourceDependency::texture(
            canonical_model_texture_reference(reference),
            path.clone(),
        ));
        textures.insert(
            texture.element.element_id,
            ExternalTexture {
                bytes,
                suggested_name,
            },
        );
    }
    Ok(LoadedExternalTextures {
        textures,
        dependencies,
    })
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
