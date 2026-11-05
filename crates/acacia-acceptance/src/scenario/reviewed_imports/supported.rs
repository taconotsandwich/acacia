use std::{collections::BTreeMap, path::Path};

use acacia_asset::{AssetKey, ImportTarget, ImporterSettingValue, ProjectImportStore, hash_file};
use acacia_import::ProjectImportService;
use acacia_import_cli::{ImportModelReport, StagedDependencyKind, cmd_import_model_with_service};

use super::{fixture::ReviewedModelSource, qualified_text};
use crate::ObservationValue;

mod projections;

const MODEL_KEY: &str = "project://assets/imported/reviewed-textured/reviewed-textured.gltf";
const TEXTURE_KEY: &str = "project://assets/imported/reviewed-textured/textures/reviewed-red.png";
const SOURCE_PROJECTION: &str = "exact hand-authored source dependency path and digest projection";
const STAGED_PROJECTION: &str = "exact hand-authored staged dependency path and digest projection";
const SCENE_PROJECTION: &str =
    "exact hand-authored hierarchy, mesh fields, material binding, and texture key";
const REGISTRY_PROJECTION: &str = "exact hand-authored registry dependency graph";
const OBJECT_PROJECTION: &str = "every published object digest equals the hand-authored projection";

#[derive(Debug)]
pub(super) struct SupportedImportObservation {
    source_paths: ObservationValue,
    staged_paths: ObservationValue,
    scene: ObservationValue,
    registry: ObservationValue,
    objects: ObservationValue,
}

impl SupportedImportObservation {
    pub(super) fn dependency_observations(&self) -> Vec<(&'static str, ObservationValue)> {
        vec![
            (
                "dependencies.source-paths-digests",
                self.source_paths.clone(),
            ),
            (
                "dependencies.staged-paths-digests",
                self.staged_paths.clone(),
            ),
        ]
    }

    pub(super) fn scene_observation(&self) -> (&'static str, ObservationValue) {
        ("scene.projection", self.scene.clone())
    }

    pub(super) fn registry_observations(&self) -> Vec<(&'static str, ObservationValue)> {
        vec![
            ("registry.dependency-graph", self.registry.clone()),
            ("objects.digests", self.objects.clone()),
        ]
    }
}

pub(super) fn execute(
    project: &Path,
    source: &ReviewedModelSource,
    service: &ProjectImportService,
) -> Result<SupportedImportObservation, String> {
    let report = cmd_import_model_with_service(project, &source.gltf, service)
        .map_err(|error| format!("real import worker rejected reviewed textured glTF: {error}"))?;
    let target = ImportTarget::default();
    let store = ProjectImportStore::open(project)
        .map_err(|error| format!("open published reviewed import store: {error}"))?;
    let registry = store.registry();
    let model_key = AssetKey::parse(MODEL_KEY).map_err(|error| error.to_string())?;
    let texture_key = AssetKey::parse(TEXTURE_KEY).map_err(|error| error.to_string())?;
    let model_entry = registry.lookup_by_key(&model_key);
    let texture_entry = registry.lookup_by_key(&texture_key);
    let manifest = store.manifest(&target);
    let model_record = manifest.and_then(|manifest| manifest.get(&model_key));
    let texture_record = manifest.and_then(|manifest| manifest.get(&texture_key));

    Ok(SupportedImportObservation {
        source_paths: qualified_text(
            SOURCE_PROJECTION,
            validate_source_projection(&report, source),
        ),
        staged_paths: qualified_text(
            STAGED_PROJECTION,
            validate_staged_projection(&report, project),
        ),
        scene: qualified_text(
            SCENE_PROJECTION,
            validate_scene_projection(
                &store,
                &target,
                &report,
                model_entry,
                texture_entry,
                model_record,
                texture_record,
            ),
        ),
        registry: qualified_text(
            REGISTRY_PROJECTION,
            projections::validate_registry_projection(
                project,
                &report,
                model_entry,
                texture_entry,
                model_record,
                texture_record,
            ),
        ),
        objects: qualified_text(
            OBJECT_PROJECTION,
            projections::validate_object_digests(&store, model_record, texture_record),
        ),
    })
}

fn validate_source_projection(
    report: &ImportModelReport,
    source: &ReviewedModelSource,
) -> Result<(), String> {
    let canonical_source = source
        .gltf
        .canonicalize()
        .map_err(|error| format!("canonicalize reviewed glTF: {error}"))?;
    if report.source_path != canonical_source {
        return Err(format!(
            "primary source path observed {}, expected {}",
            report.source_path.display(),
            canonical_source.display()
        ));
    }
    let expected = BTreeMap::from([
        (
            "reviewed-geometry.bin".to_owned(),
            (
                "reviewed-geometry.bin".to_owned(),
                hash_file(&source.geometry)
                    .map_err(|error| format!("hash reviewed geometry: {error}"))?
                    .to_string(),
                StagedDependencyKind::Auxiliary,
            ),
        ),
        (
            "textures/reviewed-red.png".to_owned(),
            (
                "textures/reviewed-red.png".to_owned(),
                hash_file(&source.texture)
                    .map_err(|error| format!("hash reviewed texture: {error}"))?
                    .to_string(),
                StagedDependencyKind::Texture,
            ),
        ),
    ]);
    let actual = report
        .staged_dependencies
        .iter()
        .map(|dependency| {
            Ok((
                dependency.reference.clone(),
                (
                    path_text(&dependency.source_relative_path),
                    hash_file(&dependency.source_path)
                        .map_err(|error| {
                            format!(
                                "hash source dependency {}: {error}",
                                dependency.source_path.display()
                            )
                        })?
                        .to_string(),
                    dependency.kind,
                ),
            ))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    if actual != expected {
        return Err(format!(
            "source dependency projection observed {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

fn validate_staged_projection(report: &ImportModelReport, project: &Path) -> Result<(), String> {
    let expected_primary = project.join("assets/imported/reviewed-textured/reviewed-textured.gltf");
    if report.staged_path != expected_primary {
        return Err(format!(
            "staged primary path observed {}, expected {}",
            report.staged_path.display(),
            expected_primary.display()
        ));
    }
    let source_digest = hash_file(&report.source_path)
        .map_err(|error| format!("hash reviewed primary source: {error}"))?;
    let staged_digest = hash_file(&report.staged_path)
        .map_err(|error| format!("hash staged primary source: {error}"))?;
    if source_digest != staged_digest {
        return Err(format!(
            "staged primary digest {staged_digest} differs from source digest {source_digest}"
        ));
    }
    let expected = BTreeMap::from([
        (
            "reviewed-geometry.bin".to_owned(),
            "assets/imported/reviewed-textured/reviewed-geometry.bin".to_owned(),
        ),
        (
            "textures/reviewed-red.png".to_owned(),
            "assets/imported/reviewed-textured/textures/reviewed-red.png".to_owned(),
        ),
    ]);
    let actual = report
        .staged_dependencies
        .iter()
        .map(|dependency| {
            let source = hash_file(&dependency.source_path).map_err(|error| {
                format!(
                    "hash source dependency {}: {error}",
                    dependency.source_path.display()
                )
            })?;
            let staged = hash_file(&dependency.staged_path).map_err(|error| {
                format!(
                    "hash staged dependency {}: {error}",
                    dependency.staged_path.display()
                )
            })?;
            if source != staged {
                return Err(format!(
                    "staged dependency `{}` digest {staged} differs from source digest {source}",
                    dependency.reference
                ));
            }
            let relative = dependency.staged_path.strip_prefix(project).map_err(|_| {
                format!(
                    "staged dependency {} escaped project {}",
                    dependency.staged_path.display(),
                    project.display()
                )
            })?;
            Ok((dependency.reference.clone(), path_text(relative)))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    if actual != expected {
        return Err(format!(
            "staged dependency projection observed {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_scene_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    report: &ImportModelReport,
    model_entry: Option<&acacia_asset::RegistryEntry>,
    texture_entry: Option<&acacia_asset::RegistryEntry>,
    model_record: Option<&acacia_asset::ImportRecord>,
    texture_record: Option<&acacia_asset::ImportRecord>,
) -> Result<(), String> {
    let model_entry =
        model_entry.ok_or_else(|| "reviewed model registry entry is absent".to_owned())?;
    let texture_entry =
        texture_entry.ok_or_else(|| "reviewed texture registry entry is absent".to_owned())?;
    let model_record =
        model_record.ok_or_else(|| "reviewed model manifest record is absent".to_owned())?;
    let texture_record =
        texture_record.ok_or_else(|| "reviewed texture manifest record is absent".to_owned())?;
    let texture_id = report
        .imported_texture_ids
        .as_slice()
        .first()
        .copied()
        .ok_or_else(|| "reviewed import reported no texture identity".to_owned())?;
    if report.imported_texture_ids.len() != 1 {
        return Err(format!(
            "reviewed import reported {} texture identities",
            report.imported_texture_ids.len()
        ));
    }
    if model_entry.id() != report.asset_id || model_entry.type_name() != "acacia.mesh.mesh" {
        return Err(format!(
            "model registry projection observed id={} type={}",
            model_entry.id(),
            model_entry.type_name()
        ));
    }
    if texture_entry.id() != texture_id || texture_entry.type_name() != "acacia.image.texture" {
        return Err(format!(
            "texture registry projection observed id={} type={}",
            texture_entry.id(),
            texture_entry.type_name()
        ));
    }
    let texture_setting = model_entry
        .importer()
        .and_then(|importer| importer.settings().get("textures"))
        .and_then(ImporterSettingValue::as_table)
        .and_then(|textures| textures.get("textures/reviewed-red.png"))
        .and_then(ImporterSettingValue::as_str);
    if texture_setting != Some(TEXTURE_KEY) {
        return Err(format!(
            "model texture binding observed {texture_setting:?}, expected {TEXTURE_KEY}"
        ));
    }
    projections::validate_output_projection(model_record)?;
    let texture_outputs = texture_record
        .outputs
        .iter()
        .map(|output| (output.subasset.as_deref(), output.type_name.as_str()))
        .collect::<Vec<_>>();
    if texture_outputs != [(None, "acacia.image.texture")] {
        return Err(format!(
            "texture output projection observed {texture_outputs:?}"
        ));
    }
    let texture_bytes = store
        .read_output(target, texture_id)
        .map_err(|error| format!("read reviewed texture: {error}"))?
        .ok_or_else(|| "reviewed texture output is absent".to_owned())?;
    if texture_bytes.get(..4) != Some(b"ATEX".as_slice()) {
        return Err(format!(
            "reviewed texture container prefix observed {:?}",
            texture_bytes.get(..4)
        ));
    }
    projections::validate_material_projection(store, target, model_record, texture_id)?;
    projections::validate_hierarchy_projection(store, target, model_record)?;
    projections::validate_mesh_projection(store, target, report.asset_id)
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
