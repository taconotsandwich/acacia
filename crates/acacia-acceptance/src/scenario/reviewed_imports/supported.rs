use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_asset::{
    hash_file, AssetKey, ImportTarget, ImporterSettingValue, ManifestOutput, ProjectImportStore,
};
use acacia_import::ProjectImportService;
use acacia_import_cli::{cmd_import_model_with_service, ImportModelReport, StagedDependencyKind};
use acacia_loader::{AssetLoader as _, LoadContext};
use acacia_mesh::MeshLoader;

use super::{fixture::ReviewedModelSource, qualified_text};
use crate::ObservationValue;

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
            validate_registry_projection(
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
            validate_object_digests(&store, model_record, texture_record),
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
    validate_output_projection(model_record)?;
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
    validate_material_projection(store, target, model_record, texture_id)?;
    validate_hierarchy_projection(store, target, model_record)?;
    validate_mesh_projection(store, target, report.asset_id)
}

fn validate_registry_projection(
    project: &Path,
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
    if model_entry.id() != report.asset_id || texture_entry.id() != texture_id {
        return Err("registry identities differ from the import report".to_owned());
    }
    validate_source_identity(model_record, &report.staged_path, project)?;
    validate_dependency_graph(model_record, texture_record, texture_id)
}

fn validate_source_identity(
    record: &acacia_asset::ImportRecord,
    staged_model: &Path,
    project: &Path,
) -> Result<(), String> {
    if record.action.primary().source_key().as_str() != MODEL_KEY {
        return Err(format!(
            "primary source key observed {}",
            record.action.primary().source_key()
        ));
    }
    let staged_digest =
        hash_file(staged_model).map_err(|error| format!("hash staged model: {error}"))?;
    if record.action.primary().content_sha256() != &staged_digest {
        return Err(format!(
            "primary action digest observed {}, expected {staged_digest}",
            record.action.primary().content_sha256()
        ));
    }
    let expected = BTreeMap::from([
        (
            "project://assets/imported/reviewed-textured/reviewed-geometry.bin".to_owned(),
            hash_file(&project.join("assets/imported/reviewed-textured/reviewed-geometry.bin"))
                .map_err(|error| format!("hash staged geometry: {error}"))?
                .to_string(),
        ),
        (
            TEXTURE_KEY.to_owned(),
            hash_file(&project.join("assets/imported/reviewed-textured/textures/reviewed-red.png"))
                .map_err(|error| format!("hash staged texture: {error}"))?
                .to_string(),
        ),
    ]);
    let mut actual = BTreeMap::new();
    for input in record.action.source_inputs() {
        if input.is_claimed() {
            return Err(format!(
                "model source input {} was incorrectly claimed",
                input.source_key()
            ));
        }
        let digest = input
            .content_sha256()
            .ok_or_else(|| format!("model source input {} has no digest", input.source_key()))?;
        actual.insert(input.source_key().to_string(), digest.to_string());
    }
    if actual != expected {
        return Err(format!(
            "model source-input projection observed {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

fn validate_dependency_graph(
    model: &acacia_asset::ImportRecord,
    texture: &acacia_asset::ImportRecord,
    texture_id: acacia_core::AssetId,
) -> Result<(), String> {
    let [dependency] = model.action.asset_dependencies() else {
        return Err(format!(
            "model action dependency count observed {}",
            model.action.asset_dependencies().len()
        ));
    };
    if dependency.asset_id() != texture_id
        || dependency.references() != [TEXTURE_KEY]
        || dependency.object_sha256() != Some(&texture.outputs[0].object_sha256)
    {
        return Err(format!(
            "model action dependency observed id={} references={:?} digest={:?}",
            dependency.asset_id(),
            dependency.references(),
            dependency.object_sha256()
        ));
    }
    let mesh = output(model, None)?;
    let material = output(model, Some("material/0.acaciadata"))?;
    let node = output(model, Some("node.acacia"))?;
    if mesh.dependencies != [texture_id] || material.dependencies != [texture_id] {
        return Err(format!(
            "mesh/material dependencies observed {:?}/{:?}",
            mesh.dependencies, material.dependencies
        ));
    }
    let actual_node_dependencies = node
        .dependencies
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>();
    let expected_node_dependencies =
        BTreeSet::from([mesh.asset_id.to_string(), material.asset_id.to_string()]);
    if actual_node_dependencies != expected_node_dependencies {
        return Err(format!(
            "node dependencies observed {actual_node_dependencies:?}, expected \
             {expected_node_dependencies:?}"
        ));
    }
    Ok(())
}

fn validate_output_projection(record: &acacia_asset::ImportRecord) -> Result<(), String> {
    let mut actual = record
        .outputs
        .iter()
        .map(|output| (output.subasset.clone(), output.type_name.clone()))
        .collect::<Vec<_>>();
    actual.sort();
    let expected = [
        (None, "acacia.mesh.mesh".to_owned()),
        (
            Some("material/0.acaciadata".to_owned()),
            "acacia.material.pbrmaterial".to_owned(),
        ),
        (
            Some("node.acacia".to_owned()),
            "acacia.node.nodeasset".to_owned(),
        ),
    ];
    if actual != expected {
        return Err(format!(
            "model output projection observed {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

fn validate_object_digests(
    store: &ProjectImportStore,
    model: Option<&acacia_asset::ImportRecord>,
    texture: Option<&acacia_asset::ImportRecord>,
) -> Result<(), String> {
    let model = model.ok_or_else(|| "reviewed model manifest record is absent".to_owned())?;
    let texture = texture.ok_or_else(|| "reviewed texture manifest record is absent".to_owned())?;
    for output in model.outputs.iter().chain(texture.outputs.iter()) {
        let actual = hash_file(&store.object_path(&output.object_sha256)).map_err(|error| {
            format!(
                "hash published object for subasset {:?}: {error}",
                output.subasset
            )
        })?;
        if actual != output.object_sha256 {
            return Err(format!(
                "object for subasset {:?} observed digest {actual}, expected {}",
                output.subasset, output.object_sha256
            ));
        }
    }
    Ok(())
}

fn validate_mesh_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    mesh_id: acacia_core::AssetId,
) -> Result<(), String> {
    let bytes = store
        .read_output(target, mesh_id)
        .map_err(|error| format!("read reviewed mesh: {error}"))?
        .ok_or_else(|| "reviewed mesh output is absent".to_owned())?;
    let mut context = LoadContext::new(mesh_id);
    context.extension = Some("mesh".to_owned());
    let mesh = MeshLoader
        .load(&bytes, &mut context)
        .map_err(|error| format!("decode reviewed mesh: {error}"))?;
    if mesh.positions != [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        || mesh.indices != [0, 1, 2]
        || mesh.uvs != [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
        || mesh.uv_sets.as_slice() != std::slice::from_ref(&mesh.uvs)
        || mesh.bounds.min != [0.0, 0.0, 0.0]
        || mesh.bounds.max != [1.0, 1.0, 0.0]
        || !mesh.lods.is_empty()
    {
        return Err(format!(
            "decoded mesh projection differed: positions={:?}, indices={:?}, uvs={:?}, \
             bounds={:?}..{:?}, lod-count={}",
            mesh.positions,
            mesh.indices,
            mesh.uvs,
            mesh.bounds.min,
            mesh.bounds.max,
            mesh.lods.len()
        ));
    }
    Ok(())
}

fn validate_material_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
    texture_id: acacia_core::AssetId,
) -> Result<(), String> {
    let material = output(record, Some("material/0.acaciadata"))?;
    let bytes = store
        .read_output(target, material.asset_id)
        .map_err(|error| format!("read reviewed material: {error}"))?
        .ok_or_else(|| "reviewed material output is absent".to_owned())?;
    // The material ships as the compiled `acacia_binary` envelope the runtime
    // loaders read, so the reviewed values are checked in that form.
    let decoded = acacia_binary::binary_value::decode(&bytes)
        .map_err(|error| format!("decode reviewed material: {error}"))?;
    let table = decoded
        .as_table()
        .ok_or_else(|| format!("reviewed material is not a table: {decoded:?}"))?;

    let texture = texture_id.to_string();
    for (key, expected) in [
        ("type", "acacia.material.pbrmaterial"),
        ("albedo_texture", texture.as_str()),
    ] {
        let actual = table.get(key).and_then(acacia_binary::Value::as_str);
        if actual != Some(expected) {
            return Err(format!(
                "reviewed material {key} is {actual:?}, expected `{expected}`"
            ));
        }
    }
    for (key, expected) in [("metallic", 0.125_f64), ("roughness", 0.625_f64)] {
        let actual = table.get(key).and_then(acacia_binary::Value::as_float);
        if actual != Some(expected) {
            return Err(format!(
                "reviewed material {key} is {actual:?}, expected `{expected}`"
            ));
        }
    }
    let base_color = table
        .get("base_color")
        .and_then(acacia_binary::Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(acacia_binary::Value::as_float)
                .collect::<Option<Vec<f64>>>()
        })
        .ok_or_else(|| format!("reviewed material base_color is missing: {table:?}"))?;
    if base_color.as_deref() != Some([0.25, 0.5, 0.75, 1.0].as_slice()) {
        return Err(format!(
            "reviewed material base_color is {base_color:?}, expected [0.25, 0.5, 0.75, 1.0]"
        ));
    }
    Ok(())
}

fn validate_hierarchy_projection(
    store: &ProjectImportStore,
    target: &ImportTarget,
    record: &acacia_asset::ImportRecord,
) -> Result<(), String> {
    let node_output = output(record, Some("node.acacia"))?;
    let bytes = store
        .read_output(target, node_output.asset_id)
        .map_err(|error| format!("read reviewed node: {error}"))?
        .ok_or_else(|| "reviewed node output is absent".to_owned())?;
    let file = acacia_node::binary::read_binary(&bytes)
        .map_err(|error| format!("decode reviewed node binary: {error}"))?;
    let names = file
        .nodes
        .iter()
        .map(|node| (node.id, node.name.as_str()))
        .collect::<BTreeMap<_, _>>();
    let actual = file
        .nodes
        .iter()
        .map(|node| {
            Ok((
                node.name.as_str(),
                node.parent
                    .map(|parent| {
                        names
                            .get(&parent)
                            .copied()
                            .ok_or_else(|| format!("unknown node parent {parent}"))
                    })
                    .transpose()?,
                node.components.len(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let expected = [
        ("reviewed-textured", None, 0),
        ("ReviewedRoot", Some("reviewed-textured"), 0),
        ("ReviewedTriangle", Some("ReviewedRoot"), 2),
    ];
    if actual != expected {
        return Err(format!(
            "reviewed hierarchy observed {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

fn output<'a>(
    record: &'a acacia_asset::ImportRecord,
    subasset: Option<&str>,
) -> Result<&'a ManifestOutput, String> {
    record
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == subasset)
        .ok_or_else(|| format!("reviewed manifest output {subasset:?} is absent"))
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
