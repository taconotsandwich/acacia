//! The FBX [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! `import` reads the `.fbximport` sidecar (a [`ModelImportSettings`]), resolves
//! it against the project, loads the source with ufbx (normalizing axes, units,
//! and geometry transforms), translates the scene into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via
//! [`acacia_ufbx::build_document`], and hands it to the shared
//! [`emit_model`] emitter. All asset-shaping logic lives in the shared crate; all
//! ufbx-specific decisions live in `acacia-ufbx`.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};
use acacia_model_import::{emit_model, ModelImportSettings, PassthroughEncoder, TextureEncoder};

use acacia_ufbx::{
    build_document, referenced_external_texture_files, referenced_texture_files, resolve_relative,
    ExternalTextures, ResolvedSettings,
};

use crate::settings::fbx_import_settings_path;

/// Importer logic version for FBX, participating in the input fingerprint.
/// Bumped `1` -> `2` at the ufbx cutover (the fbxcel-era importer emitted a
/// different asset shape), so caches fingerprinted under the old backend
/// reimport instead of being served stale. Bumped `2` -> `3` for strict-v1
/// generated-node dimensions, `3` -> `4` for root-owned animation controllers
/// and ordinary-node transform targets, and `4` -> `5` when authored FBX
/// texture wrap modes began emitting material samplers. Bumped to `6` for
/// combined-specular source selection and loss diagnostics.
pub const FBX_IMPORTER_VERSION_STATIC: &str = "7-static";
pub const FBX_IMPORTER_VERSION_ANIMATED: &str = "7-animation";

pub const fn fbx_importer_version(animation_enabled: bool) -> &'static str {
    if animation_enabled && cfg!(feature = "animation") {
        FBX_IMPORTER_VERSION_ANIMATED
    } else {
        FBX_IMPORTER_VERSION_STATIC
    }
}

/// Imports `.fbx` models (all versions and both ASCII and binary encodings, via
/// ufbx) into the Acacia asset set.
pub struct FbxImporter;

impl FbxImporter {
    /// Import the FBX at `ctx.source_path`, encoding embedded textures through
    /// `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (embedded bytes written verbatim); the asset
    /// pipeline injects an ATEX encoder so embedded textures are compressed
    /// like standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &mut ImportContext,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder_and_animation(ctx, texture_encoder, cfg!(feature = "animation"))
    }

    pub fn import_with_encoder_and_animation(
        &self,
        ctx: &mut ImportContext,
        texture_encoder: &dyn TextureEncoder,
        animation_enabled: bool,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = PathBuf::from(&ctx.source_path);
        let mut raw = load_sidecar(&source)?;
        if !animation_enabled || !cfg!(feature = "animation") {
            raw.import_animations = false;
            raw.import_skinning = false;
            raw.import_morphs = false;
        }
        let resolved = ResolvedSettings::resolve(&raw, ctx, "FBX")?;

        // Register every file the import reads through the same discovery
        // `input_files_for` uses, so the pre-flight and post-import fingerprints
        // agree and editing the sidecar or any external texture (or creating a
        // currently-missing one) triggers a reimport.
        for input in model_input_files(&source) {
            ctx.add_input_file(input);
        }

        let bytes = fs::read(&source)?;
        let scene = load_scene(&bytes, resolved.scale)?;
        // ufbx embeds FBX textures, so no externally-resolved bytes are needed.
        let document = build_document(&scene, &resolved, "fbx-import", &ExternalTextures::new());

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for FbxImporter {
    fn extensions(&self) -> &[&str] {
        &["fbx"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn input_files_for(&self, source: &Path, _asset_dir: &Path) -> Vec<PathBuf> {
        model_input_files(source)
    }

    fn version(&self) -> &'static str {
        fbx_importer_version(cfg!(feature = "animation"))
    }
}

/// Every external file an FBX import depends on, resolved to filesystem paths:
/// the `.fbximport` sidecar (when present) and each external texture the scene
/// references (ufbx-embedded textures carry no external file and are excluded).
/// Shared by [`FbxImporter::import_with_encoder`] and
/// [`FbxImporter::input_files_for`] so the registered input set never drifts
/// from what the import reads.
///
/// Texture discovery needs a full ufbx parse, so this runs on every
/// discovery/stale pass, not just on reimport; ufbx is fast enough that the
/// no-drift guarantee is worth the cost. References that cannot be resolved to a
/// path (empty or base-less relative) are skipped; missing-but-named files are
/// still listed so their later creation triggers a reimport.
pub fn model_input_files(source: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sidecar = fbx_import_settings_path(source);
    if sidecar.exists() {
        files.push(sidecar);
    }
    if let Ok(bytes) = fs::read(source) {
        if let Ok(scene) = load_scene(&bytes, 1.0) {
            let base = source.parent();
            for reference in referenced_external_texture_files(&scene) {
                if let Some(path) = resolve_relative(base, &reference) {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    files.dedup();
    files
}

/// The external files (textures) an FBX source references, for the import
/// pipeline's dependency fingerprint.
pub fn referenced_external_files(path: &Path) -> Result<Vec<String>, AssetRegistryError> {
    let bytes = fs::read(path)?;
    let scene = load_scene(&bytes, 1.0)?;
    Ok(referenced_texture_files(&scene))
}

fn load_sidecar(source: &Path) -> Result<ModelImportSettings, AssetRegistryError> {
    let path = fbx_import_settings_path(source);
    if !path.exists() {
        return Ok(ModelImportSettings::default());
    }
    let text = fs::read_to_string(&path)?;
    toml::from_str::<ModelImportSettings>(&text).map_err(|err| {
        AssetRegistryError::Import(format!(
            "invalid FBX import settings {}: {err}",
            path.display()
        ))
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
