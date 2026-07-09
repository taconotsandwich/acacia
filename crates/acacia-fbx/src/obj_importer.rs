//! The OBJ [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! ufbx parses Wavefront `.obj` geometry natively, but an in-memory load does
//! not read the companion `.mtl` material library or the external image files
//! its maps (`map_Kd`, ...) name. This importer resolves those the way the glTF
//! frontend resolves external URIs: it reads the `.mtl` (named by the `.obj`'s
//! `mtllib` statement, plus a same-stem fallback) and feeds it to ufbx via
//! `obj_mtl_data`, then resolves and reads each referenced texture image and
//! hands the bytes to the shared [`crate::frontend`] so they embed exactly like
//! a glTF external image. Every resolved file is registered as an import input so
//! editing it triggers a reimport. All asset-shaping logic lives in the shared
//! crate; the scene -> [`ModelDocument`](acacia_model_import::ModelDocument)
//! mapping is the same code path the FBX importer uses.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};
use acacia_model_import::{emit_model, ModelImportSettings, PassthroughEncoder, TextureEncoder};

use crate::frontend::{self, ExternalTexture, ExternalTextures};
use crate::settings::{obj_import_settings_path, ResolvedSettings};

/// Imports Wavefront `.obj` models (with their `.mtl` material library) into the
/// Acacia asset set.
pub struct ObjImporter;

impl ObjImporter {
    /// Import the OBJ at `ctx.source_path`, encoding textures through
    /// `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (bytes written verbatim); the asset pipeline
    /// injects an ATEX encoder so a model's textures are compressed like
    /// standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &mut ImportContext,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = PathBuf::from(&ctx.source_path);
        let raw = load_sidecar(&source)?;
        let resolved = ResolvedSettings::resolve(&raw, ctx)?;

        let sidecar = obj_import_settings_path(&source);
        if sidecar.exists() {
            ctx.add_input_file(sidecar);
        }

        let bytes = fs::read(&source)?;
        let mtl_data = load_material_library(ctx, &source, &bytes);
        let scene = load_scene(&bytes, resolved.scale, &source, mtl_data)?;

        let external = resolve_external_textures(ctx, &scene, source.parent());
        let document = frontend::build_document(&scene, &resolved, "obj-import", &external);

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for ObjImporter {
    fn extensions(&self) -> &[&str] {
        &["obj"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }
}

fn load_sidecar(source: &Path) -> Result<ModelImportSettings, AssetRegistryError> {
    let path = obj_import_settings_path(source);
    if !path.exists() {
        return Ok(ModelImportSettings::default());
    }
    let text = fs::read_to_string(&path)?;
    toml::from_str::<ModelImportSettings>(&text).map_err(|err| {
        AssetRegistryError::Import(format!(
            "invalid OBJ import settings {}: {err}",
            path.display()
        ))
    })
}

/// Load an OBJ buffer with the engine's normalization options, feeding `mtl_data`
/// as the material library when non-empty. The options mirror the FBX loader:
/// right-handed Y-up target axes, unit scale baked into transforms, geometry
/// transforms resolved to helper nodes, and generated missing normals. Setting
/// `filename` lets ufbx resolve each texture map to a path relative to the source.
fn load_scene(
    bytes: &[u8],
    scale: f32,
    source: &Path,
    mtl_data: Vec<u8>,
) -> Result<ufbx::SceneRoot, AssetRegistryError> {
    let mut opts = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0 / scale as f64,
        space_conversion: ufbx::SpaceConversion::AdjustTransforms,
        geometry_transform_handling: ufbx::GeometryTransformHandling::HelperNodes,
        generate_missing_normals: true,
        filename: source.to_string_lossy().into_owned().into(),
        ..Default::default()
    };
    if !mtl_data.is_empty() {
        opts.obj_mtl_data = mtl_data.into();
    }
    ufbx::load_memory(bytes, opts)
        .map_err(|err| AssetRegistryError::Import(format!("OBJ parse error: {err:?}")))
}

/// Read the OBJ's material library into a single blob for `obj_mtl_data`,
/// registering each resolved `.mtl` as an import input. Candidates are the files
/// named by every `mtllib` statement plus a same-stem fallback (`model.obj` ->
/// `model.mtl`); missing candidates are skipped.
fn load_material_library(ctx: &mut ImportContext, source: &Path, obj_bytes: &[u8]) -> Vec<u8> {
    let base = source.parent();
    let mut candidates = referenced_mtl_files(obj_bytes);
    if let Some(stem) = source.file_stem().and_then(|stem| stem.to_str()) {
        let same_stem = format!("{stem}.mtl");
        if !candidates
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&same_stem))
        {
            candidates.push(same_stem);
        }
    }

    let mut data = Vec::new();
    for candidate in candidates {
        let Some(path) = resolve_relative(base, &candidate) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        ctx.add_input_file(path);
        if !data.is_empty() {
            data.push(b'\n');
        }
        data.extend_from_slice(&bytes);
    }
    data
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

/// Resolve every texture ufbx surfaced to bytes on disk, registering each as an
/// import input. Files that cannot be read are skipped; the shared frontend then
/// falls back to a material `*_source` path string for that slot.
fn resolve_external_textures(
    ctx: &mut ImportContext,
    scene: &ufbx::Scene,
    base: Option<&Path>,
) -> ExternalTextures {
    let mut external = ExternalTextures::new();
    for texture in &scene.textures {
        let Some(path) = resolve_texture_path(base, texture) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        ctx.add_input_file(path.clone());
        let suggested_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
        external.insert(
            texture.element.element_id,
            ExternalTexture {
                bytes,
                suggested_name,
            },
        );
    }
    external
}

fn resolve_texture_path(base: Option<&Path>, texture: &ufbx::Texture) -> Option<PathBuf> {
    resolve_relative(base, texture.relative_filename.as_ref())
        .or_else(|| resolve_relative(base, texture.filename.as_ref()))
}

/// Join a (possibly backslash-separated) reference against the source directory,
/// passing absolute references through unchanged. Empty references yield `None`.
fn resolve_relative(base: Option<&Path>, reference: &str) -> Option<PathBuf> {
    let reference = reference.trim().replace('\\', "/");
    if reference.is_empty() {
        return None;
    }
    let path = Path::new(&reference);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        base.map(|base| base.join(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn referenced_mtl_files_reads_mtllib_lines() {
        let obj = b"mtllib cube.mtl\no Cube\nmtllib extra.mtl cube.mtl\nv 0 0 0\n";
        assert_eq!(
            referenced_mtl_files(obj),
            vec!["cube.mtl".to_string(), "extra.mtl".to_string()]
        );
    }

    #[test]
    fn referenced_mtl_files_ignores_non_mtllib() {
        let obj = b"# mtllib comment\nusemtl cube.mtl\nv 0 0 0\n";
        assert!(referenced_mtl_files(obj).is_empty());
    }

    #[test]
    fn resolve_relative_joins_against_base() {
        let base = Path::new("/models");
        assert_eq!(
            resolve_relative(Some(base), "textures\\color.png"),
            Some(PathBuf::from("/models/textures/color.png"))
        );
        assert_eq!(
            resolve_relative(Some(base), "/abs/color.png"),
            Some(PathBuf::from("/abs/color.png"))
        );
        assert_eq!(resolve_relative(Some(base), "   "), None);
    }
}
