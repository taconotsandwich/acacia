//! The OBJ [`Importer`]: a thin ufbx frontend over the shared model IR.
//!
//! ufbx parses Wavefront `.obj` geometry natively, but an in-memory load does
//! not read the companion `.mtl` material library or the external image files
//! its maps (`map_Kd`, ...) name. This importer resolves those the way the glTF
//! frontend resolves external URIs: it reads the `.mtl` (named by the `.obj`'s
//! `mtllib` statement, plus a same-stem fallback) and feeds it to ufbx via
//! `obj_mtl_data`, then resolves and reads each referenced texture image and
//! hands the bytes to the shared `acacia-ufbx` frontend so they embed exactly
//! like a glTF external image. Every resolved file is registered as an import input so
//! editing it triggers a reimport. All asset-shaping logic lives in the shared
//! crate; the scene -> [`ModelDocument`](acacia_model_import::ModelDocument)
//! mapping is the same code path the FBX importer uses.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_model_import::{emit_model, ModelImportSettings, PassthroughEncoder, TextureEncoder};

use acacia_ufbx::{
    build_document, resolve_relative, ExternalTexture, ExternalTextures, ResolvedSettings,
};

use crate::settings::obj_import_settings_path;

/// V1 importer logic fingerprint for OBJ.
pub const OBJ_IMPORTER_V1: &str = "v1";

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
        let source = PathBuf::from(ctx.source_path());
        let raw = load_sidecar(&source)?;
        let resolved = ResolvedSettings::resolve(&raw, ctx, "OBJ")?;

        let bytes = fs::read(&source)?;
        let mtl_data = read_material_library(&mtl_candidate_paths(&source, &bytes));
        let scene = load_scene(&bytes, resolved.scale, &source, mtl_data)?;

        let external = resolve_external_textures(&scene, source.parent());
        let document = build_document(&scene, &resolved, "obj-import", &external);

        emit_model(ctx, &document, &raw, texture_encoder)
    }
}

impl Importer for ObjImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "obj",
            OBJ_IMPORTER_V1,
            "acacia-import-obj",
            ["obj"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema()
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let sidecar = obj_import_settings_path(source);
        let settings = load_sidecar(source)?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(model_input_files(source))?
            .with_claimed_sources(vec![sidecar])?
            .with_resolved_asset_references(request, settings.asset_references())?)
    }
}

/// Every external file an OBJ import depends on, resolved to filesystem paths:
/// the `.objimport` sidecar (when present), the `.mtl` libraries the `.obj`
/// names, and the texture images those `.mtl` maps reference. Shared by
/// [`ObjImporter::import_with_encoder`] and [`ObjImporter::analyze`] so
/// the two never disagree about what the import reads.
///
/// Texture discovery needs a full ufbx parse fed the `.mtl` data (ufbx reads
/// neither the material library nor its images during an in-memory load, and
/// these bindings expose no geometry-skipping load flag). ufbx is fast, but note
/// this runs on every discovery/stale pass, not just on reimport.
pub fn model_input_files(source: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sidecar = obj_import_settings_path(source);
    files.push(sidecar);
    let Ok(bytes) = fs::read(source) else {
        return dedup_sorted(files);
    };
    let mtl_paths = mtl_candidate_paths(source, &bytes);
    files.extend(mtl_paths.iter().cloned());
    let mtl_data = read_material_library(&mtl_paths);
    if let Ok(scene) = load_scene(&bytes, 1.0, source, mtl_data) {
        let base = source.parent();
        for texture in &scene.textures {
            if let Some(path) = resolve_texture_path(base, texture) {
                files.push(path);
            }
        }
    }
    dedup_sorted(files)
}

fn dedup_sorted(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort();
    files.dedup();
    files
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

/// The resolved `.mtl` candidate paths an OBJ references: every file named by a
/// `mtllib` statement plus a same-stem fallback (`model.obj` -> `model.mtl`),
/// resolved against the source directory. Both existing and currently-missing
/// candidates are returned so a later-created `.mtl` triggers a reimport. Shared
/// by discovery and `import`, so the registered input set never drifts from what
/// the material load actually consumes.
fn mtl_candidate_paths(source: &Path, obj_bytes: &[u8]) -> Vec<PathBuf> {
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
    candidates
        .iter()
        .filter_map(|candidate| resolve_relative(base, candidate))
        .collect()
}

/// Concatenate the readable `.mtl` candidate files into a single blob for
/// ufbx's `obj_mtl_data`. Missing candidates are skipped; the shared frontend
/// then falls back to a material `*_source` path string for any unresolved slot.
fn read_material_library(mtl_paths: &[PathBuf]) -> Vec<u8> {
    let mut data = Vec::new();
    for path in mtl_paths {
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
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

/// Resolve every texture ufbx surfaced to bytes on disk. Files that cannot be
/// read are skipped; the shared frontend then falls back to a material
/// `*_source` path string for that slot. Input-file registration is handled up
/// front via [`model_input_files`], so this no longer touches the context.
fn resolve_external_textures(scene: &ufbx::Scene, base: Option<&Path>) -> ExternalTextures {
    let mut external = ExternalTextures::new();
    for texture in &scene.textures {
        let Some(path) = resolve_texture_path(base, texture) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
        let asset_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/test.obj").unwrap();
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap()
    }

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

    /// A same-stem `.mtl` is always a candidate, even when the `.obj` names no
    /// `mtllib`, so creating `model.mtl` later triggers a reimport.
    #[test]
    fn mtl_candidate_paths_includes_mtllib_and_same_stem_fallback() {
        let source = Path::new("/models/prop.obj");
        let obj = b"mtllib shared.mtl\nv 0 0 0\n";
        let paths = mtl_candidate_paths(source, obj);
        assert!(paths.contains(&PathBuf::from("/models/shared.mtl")));
        assert!(paths.contains(&PathBuf::from("/models/prop.mtl")));
    }

    /// `model_input_files` walks the `mtllib` -> `.mtl` -> `map_*` chain and
    /// reports the `.mtl` and each texture image as filesystem paths. This is
    /// exactly the set `import` registers, so the pre-flight fingerprint matches.
    #[test]
    fn model_input_files_reports_mtl_and_texture_chain() {
        let dir = tempfile::tempdir().expect("tempdir");
        let obj = dir.path().join("cube.obj");
        fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
        fs::write(
            dir.path().join("cube.mtl"),
            "newmtl Red\nKd 0.8 0.1 0.1\nmap_Kd diffuse.png\n",
        )
        .expect("write mtl");
        fs::write(dir.path().join("diffuse.png"), b"not-a-real-png").expect("write png");

        let inputs = model_input_files(&obj);
        assert!(
            inputs.contains(&dir.path().join("cube.mtl")),
            "mtl must be reported: {inputs:?}"
        );
        assert!(
            inputs.contains(&dir.path().join("diffuse.png")),
            "map_Kd texture must be reported: {inputs:?}"
        );
    }

    /// A `map_Kd` naming a file that does not exist is still reported, so
    /// creating that texture later re-triggers the import (the reference lives in
    /// the `.mtl`, whose bytes do not change when the texture appears).
    #[test]
    fn model_input_files_reports_missing_texture() {
        let dir = tempfile::tempdir().expect("tempdir");
        let obj = dir.path().join("cube.obj");
        fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
        fs::write(
            dir.path().join("cube.mtl"),
            "newmtl Red\nKd 1 1 1\nmap_Kd absent.png\n",
        )
        .expect("write mtl");

        let inputs = model_input_files(&obj);
        assert!(
            inputs.contains(&dir.path().join("absent.png")),
            "missing texture must still be listed: {inputs:?}"
        );
    }

    #[test]
    fn analysis_claims_sidecar_but_not_model_references() {
        let dir = tempfile::tempdir().expect("tempdir");
        let obj = dir.path().join("cube.obj");
        let mtl = dir.path().join("cube.mtl");
        fs::write(&obj, "mtllib cube.mtl\nv 0 0 0\n").expect("write obj");
        fs::write(&mtl, "newmtl Material\n").expect("write mtl");

        let analysis = ObjImporter
            .analyze(&analyze_request(&obj, dir.path()))
            .expect("analyze OBJ");
        assert_eq!(
            analysis.claimed_sources(),
            vec![obj_import_settings_path(&obj)]
        );
        assert!(!analysis.claimed_sources().contains(&mtl));
        assert!(analysis.fingerprint_inputs().contains(&mtl));
    }
}
