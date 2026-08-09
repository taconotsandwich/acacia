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

/// Typed-payload importer algorithm identity for OBJ.
pub const OBJ_IMPORTER_ALGORITHM: &str = "typed-payload";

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
        let source =
            canonical_model_source_input(Path::new(ctx.source_path()), asset_root, "OBJ source")?;
        let raw = decode_model_import_settings(ctx.settings(), model_import_capabilities())?;
        let resolved = ResolvedModelImportSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let mtl_paths = material_library_paths(&source, &bytes, asset_root)?;
        let mtl_data = read_material_library(&mtl_paths, asset_root)?;
        let scene = load_scene(&bytes, resolved.scale, &source, mtl_data)?;

        let external = load_external_textures(&scene, source.parent(), asset_root)?.textures;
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

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        decode_model_import_settings(&request.settings, model_import_capabilities())?;
        Ok(())
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let settings =
            decode_model_import_settings(request.settings(), model_import_capabilities())?;
        let source = Path::new(request.source_path());
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_source_inputs(model_input_files(source, Path::new(request.asset_root()))?)?
            .with_resolved_asset_references(request, settings.asset_references())?)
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
    let source = canonical_model_source_input(source, asset_root, "OBJ source")?;
    let bytes = fs::read(&source)?;
    let mut dependencies = material_library_dependencies(&source, &bytes, asset_root)?;
    let mtl_paths = dependencies
        .iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<Vec<_>>();
    let mtl_data = read_material_library(&mtl_paths, asset_root)?;
    let scene = load_scene(&bytes, 1.0, &source, mtl_data)?;
    dependencies.extend(load_external_textures(&scene, source.parent(), asset_root)?.dependencies);
    Ok(dependencies)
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

fn material_library_paths(
    source: &Path,
    obj_bytes: &[u8],
    asset_root: &Path,
) -> Result<Vec<PathBuf>, AssetRegistryError> {
    Ok(
        material_library_dependencies(source, obj_bytes, asset_root)?
            .into_iter()
            .map(|dependency| dependency.source_path().to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    )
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
            AssetRegistryError::Import(format!(
                "OBJ material library has no source directory: {reference}"
            ))
        })?;
        let kind = format!("OBJ material library '{reference}'");
        let path = canonical_model_source_input(&candidate, asset_root, &kind)?;
        if !dependencies
            .iter()
            .any(|dependency: &ModelSourceDependency| {
                dependency.reference() == canonical_reference
                    && dependency.source_path() == path.as_path()
            })
        {
            dependencies.push(ModelSourceDependency::auxiliary(canonical_reference, path));
        }
    }
    Ok(dependencies)
}

fn read_material_library(
    mtl_paths: &[PathBuf],
    asset_root: &Path,
) -> Result<Vec<u8>, AssetRegistryError> {
    let mut data = Vec::new();
    for path in mtl_paths {
        let canonical = canonical_model_source_input(path, asset_root, "OBJ material library")?;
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

struct LoadedExternalTextures {
    textures: ExternalTextures,
    dependencies: Vec<ModelSourceDependency>,
}

fn load_external_textures(
    scene: &ufbx::Scene,
    base: Option<&Path>,
    asset_root: &Path,
) -> Result<LoadedExternalTextures, AssetRegistryError> {
    let mut textures = ExternalTextures::new();
    let mut dependencies = Vec::new();
    for texture in &scene.textures {
        if !texture.content.is_empty() {
            continue;
        }
        let reference = texture_reference(texture);
        let path = resolve_relative(base, &reference).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "OBJ texture {} has no usable external file reference",
                texture.element.element_id
            ))
        })?;
        let path = canonical_model_source_input(&path, asset_root, "OBJ texture")?;
        let bytes = fs::read(&path).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to read OBJ texture at '{}': {error}",
                path.display()
            ))
        })?;
        if bytes.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "OBJ texture at '{}' is empty",
                path.display()
            )));
        }
        let suggested_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        dependencies.push(ModelSourceDependency::texture(reference, path.clone()));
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

fn texture_reference(texture: &ufbx::Texture) -> String {
    let relative = canonical_model_texture_reference(texture.relative_filename.as_ref());
    if relative.is_empty() {
        canonical_model_texture_reference(texture.filename.as_ref())
    } else {
        relative
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
        let source = source.canonicalize().unwrap();
        let asset_root = asset_root.canonicalize().unwrap();
        let asset_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/test.obj").unwrap();
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            acacia_model_import::model_import_settings_schema(model_import_capabilities())
                .defaults(),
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

    #[test]
    fn material_library_paths_use_only_declared_mtllib_entries() {
        let dir = tempfile::tempdir().expect("tempdir");
        let asset_root = dir.path().canonicalize().unwrap();
        let source = dir.path().join("prop.obj");
        let shared = dir.path().join("shared.mtl");
        fs::write(&shared, "newmtl Shared\n").expect("write mtl");

        let paths =
            material_library_paths(&source, b"mtllib shared.mtl\nv 0 0 0\n", &asset_root).unwrap();
        assert_eq!(paths, vec![fs::canonicalize(&shared).unwrap()]);
        assert!(material_library_paths(&source, b"v 0 0 0\n", &asset_root)
            .unwrap()
            .is_empty());
    }

    /// `model_input_files` walks the `mtllib` -> `.mtl` -> `map_*` chain and
    /// reports the `.mtl` and each texture image as filesystem paths. This is
    /// exactly the set `import` registers, so the action identity matches.
    #[test]
    fn model_input_files_reports_mtl_and_texture_chain() {
        let dir = tempfile::tempdir().expect("tempdir");
        let asset_root = dir.path().canonicalize().unwrap();
        let obj = dir.path().join("cube.obj");
        fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
        fs::write(
            dir.path().join("cube.mtl"),
            "newmtl Red\nKd 0.8 0.1 0.1\nmap_Kd diffuse.png\n",
        )
        .expect("write mtl");
        fs::write(dir.path().join("diffuse.png"), b"not-a-real-png").expect("write png");

        let inputs = model_input_files(&obj, &asset_root).unwrap();
        assert!(
            inputs.contains(&fs::canonicalize(dir.path().join("cube.mtl")).unwrap()),
            "mtl must be reported: {inputs:?}"
        );
        assert!(
            inputs.contains(&fs::canonicalize(dir.path().join("diffuse.png")).unwrap()),
            "map_Kd texture must be reported: {inputs:?}"
        );
    }

    #[test]
    fn model_input_files_rejects_missing_texture() {
        let dir = tempfile::tempdir().expect("tempdir");
        let asset_root = dir.path().canonicalize().unwrap();
        let obj = dir.path().join("cube.obj");
        fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").expect("write obj");
        fs::write(
            dir.path().join("cube.mtl"),
            "newmtl Red\nKd 1 1 1\nmap_Kd absent.png\n",
        )
        .expect("write mtl");

        let error = model_input_files(&obj, &asset_root).unwrap_err();
        assert!(error.to_string().contains("absent.png"));
    }

    #[test]
    fn analysis_rejects_material_library_outside_asset_root_before_reading() {
        let project = tempfile::tempdir().expect("tempdir");
        let project = project.path().canonicalize().unwrap();
        let asset_root = project.join("assets");
        fs::create_dir(&asset_root).unwrap();
        let obj = asset_root.join("cube.obj");
        fs::write(&obj, "mtllib ../outside.mtl\nv 0 0 0\n").unwrap();
        fs::write(project.join("outside.mtl"), "newmtl Outside\n").unwrap();

        let error = model_input_files(&obj, &asset_root)
            .expect_err("analysis must reject an out-of-root material library");
        assert!(error.to_string().contains("outside model asset root"));
    }

    #[test]
    fn analysis_rejects_texture_outside_asset_root_before_reading() {
        let project = tempfile::tempdir().expect("tempdir");
        let project = project.path().canonicalize().unwrap();
        let asset_root = project.join("assets");
        fs::create_dir(&asset_root).unwrap();
        let obj = asset_root.join("cube.obj");
        fs::write(&obj, "mtllib cube.mtl\nusemtl Red\nv 0 0 0\n").unwrap();
        fs::write(
            asset_root.join("cube.mtl"),
            "newmtl Red\nKd 1 1 1\nmap_Kd ../outside.png\n",
        )
        .unwrap();
        fs::write(project.join("outside.png"), b"outside").unwrap();

        let error = model_input_files(&obj, &asset_root)
            .expect_err("analysis must reject an out-of-root texture");
        assert!(error.to_string().contains("outside model asset root"));
    }

    #[test]
    fn analysis_rejects_nonregular_material_library_before_reading() {
        let project = tempfile::tempdir().expect("tempdir");
        let project = project.path().canonicalize().unwrap();
        let asset_root = project.join("assets");
        fs::create_dir(&asset_root).unwrap();
        let obj = asset_root.join("cube.obj");
        fs::write(&obj, "mtllib directory.mtl\nv 0 0 0\n").unwrap();
        fs::create_dir(asset_root.join("directory.mtl")).unwrap();

        let error = model_input_files(&obj, &asset_root)
            .expect_err("analysis must reject a nonregular material library");
        assert!(error.to_string().contains("must be a regular file"));
    }

    #[test]
    fn analysis_declares_material_library_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let obj = dir.path().join("cube.obj");
        let mtl = dir.path().join("cube.mtl");
        fs::write(&obj, "mtllib cube.mtl\nv 0 0 0\n").expect("write obj");
        fs::write(&mtl, "newmtl Material\n").expect("write mtl");

        let analysis = ObjImporter
            .analyze(&analyze_request(&obj, dir.path()))
            .expect("analyze OBJ");
        assert!(analysis
            .source_inputs()
            .contains(&fs::canonicalize(mtl).unwrap()));
    }
}
