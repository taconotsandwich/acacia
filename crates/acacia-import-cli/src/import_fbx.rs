use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use acacia_core::AssetId;
use acacia_import::ImporterRegistry;
use acacia_project::manifest::ProjectManifest;

use crate::error::ImportCliError as CliError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedSidecar {
    pub reference: String,
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFbxReport {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub asset_id: AssetId,
    pub staged_sidecars: Vec<StagedSidecar>,
    pub missing_sidecars: Vec<String>,
    pub imported_sidecar_ids: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedFbx {
    pub source_path: PathBuf,
    pub staged_path: PathBuf,
    pub staged_sidecars: Vec<StagedSidecar>,
    pub missing_sidecars: Vec<String>,
}

pub fn cmd_import_fbx(project_dir: &Path, source_path: &Path) -> Result<ImportFbxReport, CliError> {
    let staged = stage_external_fbx(project_dir, source_path)?;
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_dir.join(".acacia-cache");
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
        if supported_sidecar_extension(&sidecar.staged_path) {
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
    write_fbx_import_settings(&staged.staged_path, &imported_textures)?;
    let asset_id = pipeline.import_file_force(&staged.staged_path)?;
    pipeline.save_state()?;

    Ok(ImportFbxReport {
        source_path: staged.source_path,
        staged_path: staged.staged_path,
        asset_id,
        staged_sidecars: staged.staged_sidecars,
        missing_sidecars: staged.missing_sidecars,
        imported_sidecar_ids,
    })
}

pub fn stage_external_fbx(project_dir: &Path, source_path: &Path) -> Result<StagedFbx, CliError> {
    if !source_path.exists() {
        return Err(CliError::Other(format!(
            "FBX source does not exist: {}",
            source_path.display()
        )));
    }
    if !source_path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("fbx"))
    {
        return Err(CliError::Other(format!(
            "expected a .fbx file: {}",
            source_path.display()
        )));
    }

    let source_path = source_path.canonicalize()?;
    let mut references = acacia_fbx::referenced_external_files(&source_path)?;
    references.extend(fbx_import_settings_texture_references(
        &fbx_import_settings_path_for(&source_path),
    )?);
    references.sort();
    references.dedup();
    stage_external_fbx_with_references(project_dir, &source_path, &references)
}

fn stage_external_fbx_with_references(
    project_dir: &Path,
    source_path: &Path,
    references: &[String],
) -> Result<StagedFbx, CliError> {
    let source_dir = source_path.parent().ok_or_else(|| {
        CliError::Other(format!(
            "FBX source has no parent directory: {}",
            source_path.display()
        ))
    })?;
    let source_name = source_path.file_name().ok_or_else(|| {
        CliError::Other(format!(
            "FBX source has no file name: {}",
            source_path.display()
        ))
    })?;
    let stem = source_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("fbx");
    let stage_dir = project_dir
        .join("assets")
        .join("imported")
        .join(sanitize_import_folder(stem));
    std::fs::create_dir_all(&stage_dir)?;

    let staged_path = stage_dir.join(source_name);
    copy_if_different(source_path, &staged_path)?;
    let source_settings = fbx_import_settings_path_for(source_path);
    if source_settings.exists() {
        let staged_settings = fbx_import_settings_path_for(&staged_path);
        copy_if_different(&source_settings, &staged_settings)?;
    }

    let mut staged_sidecars = Vec::new();
    let mut missing_sidecars = Vec::new();
    for reference in references {
        let normalized = reference.replace('\\', "/");
        let candidate = source_sidecar_path(source_dir, &normalized);
        if !candidate.exists() {
            missing_sidecars.push(normalized);
            continue;
        }

        let destination = sidecar_destination_path(&stage_dir, &normalized, &candidate)?;
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let canonical_candidate = candidate.canonicalize()?;
        copy_if_different(&canonical_candidate, &destination)?;
        staged_sidecars.push(StagedSidecar {
            reference: normalized,
            source_path: canonical_candidate,
            staged_path: destination,
        });
    }

    Ok(StagedFbx {
        source_path: source_path.to_path_buf(),
        staged_path,
        staged_sidecars,
        missing_sidecars,
    })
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
        "fbx".to_string()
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

fn fbx_import_settings_path_for(path: &Path) -> PathBuf {
    path.with_extension("fbximport")
}

fn supported_sidecar_extension(path: &Path) -> bool {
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

fn fbx_import_settings_texture_references(path: &Path) -> Result<Vec<String>, CliError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path)?;
    let root = toml::from_str::<toml::Value>(&text).map_err(|err| {
        CliError::Other(format!(
            "failed to parse FBX import settings {}: {err}",
            path.display()
        ))
    })?;
    let mut references = Vec::new();
    collect_fbx_import_settings_texture_references(&root, &mut references);
    references.sort();
    references.dedup();
    Ok(references)
}

fn collect_fbx_import_settings_texture_references(value: &toml::Value, out: &mut Vec<String>) {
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
            toml::Value::Table(_) => collect_fbx_import_settings_texture_references(value, out),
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

fn write_fbx_import_settings(
    staged_fbx_path: &Path,
    textures: &BTreeMap<String, String>,
) -> Result<(), CliError> {
    let path = fbx_import_settings_path_for(staged_fbx_path);
    let mut root = if path.exists() {
        let existing = std::fs::read_to_string(&path)?;
        toml::from_str::<toml::Value>(&existing)
            .map_err(|err| {
                CliError::Other(format!(
                    "failed to parse existing FBX import settings {}: {err}",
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
        .map_err(|err| CliError::Other(format!("failed to write FBX import settings: {err}")))?;
    std::fs::write(path, text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_external_fbx_with_references_copies_source_and_sidecars() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("Hero Model.fbx");
        let texture_dir = external.path().join("textures");
        std::fs::create_dir_all(&texture_dir).expect("texture dir");
        let texture = texture_dir.join("albedo.png");
        std::fs::write(&source, b"fbx").expect("write fbx");
        std::fs::write(&texture, b"png").expect("write texture");

        let staged = stage_external_fbx_with_references(
            project.path(),
            &source.canonicalize().expect("source canonical"),
            &["textures/albedo.png".to_string(), "missing.png".to_string()],
        )
        .expect("stage fbx");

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
    fn stage_external_fbx_rejects_non_fbx_path() {
        let external = tempfile::tempdir().expect("external tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = external.path().join("image.png");
        std::fs::write(&source, b"png").expect("write source");

        let result = stage_external_fbx(project.path(), &source);

        assert!(result.is_err());
    }

    #[test]
    fn write_fbx_import_settings_uses_stable_texture_paths() {
        let project = tempfile::tempdir().expect("project tempdir");
        let staged = project.path().join("assets/imported/Hero/Hero.fbx");
        std::fs::create_dir_all(staged.parent().unwrap()).expect("stage dir");
        std::fs::write(&staged, b"fbx").expect("fbx");

        let mut textures = BTreeMap::new();
        textures.insert(
            "textures/albedo.png".to_string(),
            "imported/Hero/textures/albedo.png".to_string(),
        );

        write_fbx_import_settings(&staged, &textures).expect("write settings");

        let text = std::fs::read_to_string(staged.with_extension("fbximport")).unwrap();
        assert!(text.contains("textures/albedo.png"));
        assert!(text.contains("imported/Hero/textures/albedo.png"));
        assert!(!text.contains("550e8400-e29b-41d4-a716-446655440000"));
    }

    #[test]
    fn fbx_import_settings_texture_references_collects_material_paths() {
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

        let references = fbx_import_settings_texture_references(&settings).expect("references");

        assert_eq!(
            references,
            vec![
                "textures/body.png".to_string(),
                "textures/hair.png".to_string()
            ]
        );
    }

    #[test]
    #[ignore = "set ACACIA_TEST_FBX=/absolute/path/to/external.fbx to run this against a real DCC-authored file"]
    fn import_external_fbx_from_env_path() {
        let source = std::env::var("ACACIA_TEST_FBX").expect("ACACIA_TEST_FBX must be set");
        let project = tempfile::tempdir().expect("project tempdir");

        let report =
            cmd_import_fbx(project.path(), Path::new(&source)).expect("import external fbx");

        assert!(report.staged_path.exists());
        assert!(
            project.path().join("assets.registry").exists(),
            "external import should persist the asset registry"
        );
        assert!(
            project
                .path()
                .join(".acacia-cache/import.manifest")
                .exists(),
            "external import should persist the import manifest"
        );
    }

    #[test]
    #[ignore = "set ACACIA_LAPWING_DATA_ZIP=/absolute/path/to/LapwingData_1.0.10.zip or ACACIA_LAPWING_DATA_DIR=/absolute/path/to/LapwingData_1.0.10"]
    fn import_lapwing_purchase_data_with_path_materials() {
        let work = tempfile::tempdir().expect("work tempdir");
        let project = tempfile::tempdir().expect("project tempdir");
        let source = prepare_lapwing_dogfood_source(work.path());

        let report = cmd_import_fbx(project.path(), &source.join("Lapwing.fbx"))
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
        let second = cmd_import_fbx(project.path(), &source.join("Lapwing.fbx"))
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
