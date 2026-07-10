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

use acacia_asset::project_import_cache_dir;
use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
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
            Self::Obj => acacia_fbx::obj_import_settings_path(source),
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
            Self::Obj => acacia_fbx::obj_model_input_files(source),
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

    let mut pipeline = ImporterRegistry::with_profile_and_filter(Default::default(), |package| {
        engine_packages.contains(package)
    })
    .into_pipeline(&asset_dir, &cache_dir);
    pipeline.load_state()?;

    let mut imported_sidecar_ids = Vec::new();
    let mut imported_textures = BTreeMap::new();
    for sidecar in &staged.staged_sidecars {
        if supported_texture_extension(&sidecar.staged_path) {
            let asset_id = pipeline.import_file_force(&sidecar.staged_path)?;
            imported_sidecar_ids.push(asset_id);
            let staged_reference = sidecar
                .staged_path
                .strip_prefix(&asset_dir)
                .unwrap_or(&sidecar.staged_path)
                .to_string_lossy()
                .replace('\\', "/");
            imported_textures.insert(sidecar.reference.clone(), staged_reference);
        }
    }
    write_model_import_settings(&staged.staged_path, &imported_textures)?;
    let asset_id = pipeline.import_file_force(&staged.staged_path)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn model_reference(reference: &str, source: &Path) -> ModelReference {
        ModelReference {
            reference: reference.to_string(),
            source_path: source.to_path_buf(),
        }
    }

    #[test]
    fn stage_external_model_with_references_copies_source_and_sidecars() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("Hero Model.fbx");
        let texture_dir = external.path().join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        let texture = texture_dir.join("albedo.png");
        std::fs::write(&source, b"fbx").expect("write fbx");
        std::fs::write(&texture, b"png").expect("write texture");

        let source = source.canonicalize().expect("source canonical");
        let source_dir = source.parent().unwrap();
        let references = vec![
            model_reference(
                "textures/albedo.png",
                &source_dir.join("textures/albedo.png"),
            ),
            model_reference("missing.png", &source_dir.join("missing.png")),
        ];

        let staged = stage_external_model_with_references(
            project.path(),
            ModelFormat::Fbx,
            &source,
            &references,
        )
        .expect("stage model");

        assert!(staged.staged_path.exists());
        assert!(staged
            .staged_path
            .ends_with("assets/imported/Hero_Model/Hero Model.fbx"));
        assert_eq!(staged.staged_sidecars.len(), 1);
        assert_eq!(staged.staged_sidecars[0].reference, "textures/albedo.png");
        assert!(staged.staged_sidecars[0]
            .staged_path
            .ends_with("assets/imported/Hero_Model/textures/albedo.png"));
        assert_eq!(staged.missing_sidecars, vec!["missing.png"]);
    }

    #[test]
    fn stage_external_model_rejects_unsupported_extension() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("image.png");
        std::fs::write(&source, b"png").expect("write source");

        let result = stage_external_model(project.path(), &source);

        assert!(result.is_err());
    }

    #[test]
    fn write_model_import_settings_uses_stable_texture_paths() {
        let project = tempfile::tempdir().expect("project tempdir");
        let staged = project.path().join("assets/imported/Hero/Hero.fbx");
        std::fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
        std::fs::write(&staged, b"fbx").expect("fbx");

        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/albedo.png".to_string(),
            "imported/Hero/textures/albedo.png".to_string(),
        );

        write_model_import_settings(&staged, &textures).expect("write settings");

        let text = std::fs::read_to_string(staged.with_extension("fbximport")).unwrap();
        assert!(text.contains("textures/albedo.png"));
        assert!(text.contains("imported/Hero/textures/albedo.png"));
        assert!(!text.contains("550e8400-e29b-41d4-a716-446655440000"));
    }

    #[test]
    fn write_model_import_settings_targets_the_gltf_sidecar() {
        let project = tempfile::tempdir().expect("project tempdir");
        let staged = project.path().join("assets/imported/scene/scene.gltf");
        std::fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
        std::fs::write(&staged, b"{}").expect("gltf");

        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/wood.png".to_string(),
            "imported/scene/textures/wood.png".to_string(),
        );

        write_model_import_settings(&staged, &textures).expect("write settings");

        assert!(staged.with_extension("gltfimport").exists());
        assert!(!staged.with_extension("fbximport").exists());
    }

    #[test]
    fn model_import_settings_texture_references_collects_material_paths() {
        let external = tempfile::tempdir().expect("external tempdir");
        let settings = external.path().join("Hero.fbximport");
        std::fs::write(
            &settings,
            r#"
[materials.Body]
albedo_texture = "textures/body.png"
normal_texture = "project://assets/shared/body-normal.png"
alpha_texture = "550e8400-e29b-41d4-a716-446655440000"

[materials.Hair]
albedo_texture = "textures/hair.png"
"#,
        )
        .expect("write settings");

        let references = model_import_settings_texture_references(&settings).expect("references");

        assert_eq!(
            references,
            vec![
                "textures/body.png".to_string(),
                "textures/hair.png".to_string()
            ]
        );
    }

    /// GLB container framing, mirroring the acacia-gltf import tests: JSON
    /// chunk padded with spaces, BIN chunk padded with zeros.
    fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let json_bytes = json.as_bytes();
        let json_pad = (json_bytes.len() + 3) & !3;
        let mut json_chunk = json_bytes.to_vec();
        json_chunk.resize(json_pad, 0x20);

        let bin_pad = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.to_vec();
        bin_chunk.resize(bin_pad, 0x00);

        let total = 12 + 8 + json_pad + 8 + bin_pad;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
        out.extend_from_slice(&bin_chunk);
        out
    }

    /// The smallest model the real glTF importer accepts: one indexed triangle.
    fn triangle_glb() -> Vec<u8> {
        let mut bin = Vec::new();
        for index in [0u16, 1, 2] {
            bin.extend_from_slice(&index.to_le_bytes());
        }
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let pos_off = bin.len();
        for position in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for component in position {
                bin.extend_from_slice(&component.to_le_bytes());
            }
        }

        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}}],
"buffers":[{{"byteLength":{}}}]}}"#,
            bin.len()
        );
        glb(&json, &bin)
    }

    /// `import-model` must write fragment sub-assets and the import manifest
    /// into the editor-facing import cache — the exact location every
    /// editor-side reader resolves through `project_import_cache_dir` — and
    /// not into the build cache at `.acacia-cache/<profile>`. Runs the real
    /// CLI code path end to end against a temp project.
    #[test]
    fn import_model_writes_fragments_to_the_editor_import_cache() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            "[project]\nname = \"test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-render3d\", \"acacia-animation\"]\n",
        )
        .expect("write project manifest");
        let source = external.path().join("tri.glb");
        std::fs::write(&source, triangle_glb()).expect("write glb");

        let report = cmd_import_model(project.path(), &source).expect("import triangle glb");
        assert!(report.staged_path.exists());

        let registry_text = std::fs::read_to_string(project.path().join("assets.registry"))
            .expect("registry persisted");
        let registry =
            acacia_asset::AssetRegistry::from_toml(&registry_text).expect("registry parses");
        let node_entry = registry
            .all_entries()
            .iter()
            .find(|entry| entry.path.ends_with("#node.acacia"))
            .expect("the model import registers a node sub-asset by fragment path")
            .clone();

        let expected = acacia_asset::profile_cache_path(
            &project_import_cache_dir(project.path()),
            "desktop",
            node_entry.id,
        );
        assert!(
            expected.exists(),
            "the node fragment must land in the editor import cache at {}",
            expected.display()
        );
        assert!(
            acacia_asset::project_import_manifest_path(project.path()).exists(),
            "the import manifest must land in the editor import cache"
        );
        assert!(
            !project.path().join(".acacia-cache/desktop").exists(),
            "import-model must not write into the build cache layout"
        );
    }

    #[test]
    #[ignore = "set ACACIA_TEST_FBX=/absolute/path/to/external.fbx to run this against a real DCC-authored file"]
    fn import_external_fbx_from_env_path() {
        let source = std::env::var("ACACIA_TEST_FBX").expect("ACACIA_TEST_FBX must be set");
        let project = tempfile::tempdir().expect("project tempdir");

        let report =
            cmd_import_model(project.path(), Path::new(&source)).expect("import external fbx");

        assert!(report.staged_path.exists());
        assert!(
            project.path().join("assets.registry").exists(),
            "external import should persist the asset registry"
        );
        assert!(
            acacia_asset::project_import_manifest_path(project.path()).exists(),
            "external import should persist the import manifest"
        );
    }

    #[test]
    #[ignore = "set ACACIA_LAPWING_DATA_ZIP=/absolute/path/to/LapwingData_1.0.10.zip or ACACIA_LAPWING_DATA_DIR=/absolute/path/to/LapwingData_1.0.10"]
    fn import_lapwing_purchase_data_with_path_materials() {
        let work = tempfile::tempdir().expect("work tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = prepare_lapwing_dogfood_source(work.path());

        let report = cmd_import_model(project.path(), &source.join("Lapwing.fbx"))
            .expect("import lapwing dogfood source");
        assert_eq!(report.staged_sidecars.len(), 5);
        assert_eq!(report.imported_sidecar_ids.len(), 5);

        let staged_settings = report.staged_path.with_extension("fbximport");
        let settings = std::fs::read_to_string(staged_settings).expect("read staged settings");
        assert!(settings.contains("albedo_texture = \"textures/LapwingHair.png\""));
        assert!(settings.contains(
            "\"textures/LapwingHair.png\" = \"imported/Lapwing/textures/LapwingHair.png\""
        ));

        let registry_before =
            std::fs::read_to_string(project.path().join("assets.registry")).expect("registry");
        let second = cmd_import_model(project.path(), &source.join("Lapwing.fbx"))
            .expect("second import should be stable");
        assert_eq!(second.asset_id, report.asset_id);
        let registry_after =
            std::fs::read_to_string(project.path().join("assets.registry")).expect("registry");
        assert_eq!(registry_before, registry_after);

        assert!(registry_after.contains("#skin/0.acskin"));
        assert!(registry_after.contains("#morph/0.acmorph"));
        assert!(registry_after.contains("#material/0.acaciadata"));
    }

    fn prepare_lapwing_dogfood_source(work: &Path) -> PathBuf {
        let data_root = lapwing_data_root(work);
        let source = work.join("LapwingDogfood");
        let texture_dir = source.join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        std::fs::copy(
            data_root.join("fbx/Lapwing.fbx"),
            source.join("Lapwing.fbx"),
        )
        .expect("copy fbx");

        convert_psd_to_png(
            &data_root.join("texture/LapwingBody.psd"),
            &texture_dir.join("LapwingBody.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapwingHair.psd"),
            &texture_dir.join("LapwingHair.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapwingClothes.psd"),
            &texture_dir.join("LapwingClothes.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapBagShoes.psd"),
            &texture_dir.join("LapBagShoes.png"),
        );
        convert_psd_to_png(
            &data_root.join("texture/LapUnder.psd"),
            &texture_dir.join("LapUnder.png"),
        );
        std::fs::write(source.join("Lapwing.fbximport"), lapwing_fbximport())
            .expect("write fbximport");
        source
    }

    fn lapwing_data_root(work: &Path) -> PathBuf {
        if let Ok(path) = std::env::var("ACACIA_LAPWING_DATA_DIR") {
            return PathBuf::from(path);
        }
        let zip = std::env::var("ACACIA_LAPWING_DATA_ZIP")
            .expect("ACACIA_LAPWING_DATA_ZIP or ACACIA_LAPWING_DATA_DIR must be set");
        let extract = work.join("extract");
        std::fs::create_dir_all(&extract).expect("extract dir");
        let status = std::process::Command::new("unzip")
            .arg("-q")
            .arg(zip)
            .arg("-d")
            .arg(&extract)
            .status()
            .expect("run unzip");
        assert!(status.success(), "unzip must succeed");
        extract.join("LapwingData_1.0.10")
    }

    fn convert_psd_to_png(source: &Path, destination: &Path) {
        let status = std::process::Command::new("sips")
            .arg("-s")
            .arg("format")
            .arg("png")
            .arg(source)
            .arg("--out")
            .arg(destination)
            .status()
            .expect("run sips");
        assert!(status.success(), "sips must convert {}", source.display());
    }

    fn lapwing_fbximport() -> &'static str {
        r#"flip_uv_v = true
material_pipeline = "unlit"

[materials.LapBody]
albedo_texture = "textures/LapwingBody.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapEye]
albedo_texture = "textures/LapwingBody.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.Material]
albedo_texture = "textures/LapwingBody.png"
alpha_mode = "cutoff:0.35"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapHair]
albedo_texture = "textures/LapwingHair.png"
alpha_mode = "cutoff:0.35"
base_color = [0.78, 0.74, 0.84, 1.0]

[materials.LapClothes]
albedo_texture = "textures/LapwingClothes.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapShoesBag]
albedo_texture = "textures/LapBagShoes.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.LapwingUnderwear]
albedo_texture = "textures/LapUnder.png"
base_color = [1.0, 1.0, 1.0, 1.0]

[materials.Outline]
base_color = [0.015, 0.014, 0.02, 1.0]

[materials.LapShadow]
alpha_mode = "blend"
base_color = [0.16, 0.12, 0.16, 0.35]
"#
    }
}
