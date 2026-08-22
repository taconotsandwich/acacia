use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_asset::{ManifestOutput, ProjectImportStore};
use acacia_import_cli::ImportModelReport;
use acacia_loader::{AssetLoader as _, LoadContext};
use acacia_mesh::MeshLoader;

use super::{MODEL_KEY, TEXTURE_KEY};

pub(super) fn validate_registry_projection(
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
    let staged_digest = acacia_asset::hash_file(staged_model)
        .map_err(|error| format!("hash staged model: {error}"))?;
    if record.action.primary().content_sha256() != &staged_digest {
        return Err(format!(
            "primary action digest observed {}, expected {staged_digest}",
            record.action.primary().content_sha256()
        ));
    }
    let expected = BTreeMap::from([
        (
            "project://assets/imported/reviewed-textured/reviewed-geometry.bin".to_owned(),
            acacia_asset::hash_file(
                &project.join("assets/imported/reviewed-textured/reviewed-geometry.bin"),
            )
            .map_err(|error| format!("hash staged geometry: {error}"))?
            .to_string(),
        ),
        (
            TEXTURE_KEY.to_owned(),
            acacia_asset::hash_file(
                &project.join("assets/imported/reviewed-textured/textures/reviewed-red.png"),
            )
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

pub(super) fn validate_output_projection(
    record: &acacia_asset::ImportRecord,
) -> Result<(), String> {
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

pub(super) fn validate_object_digests(
    store: &ProjectImportStore,
    model: Option<&acacia_asset::ImportRecord>,
    texture: Option<&acacia_asset::ImportRecord>,
) -> Result<(), String> {
    let model = model.ok_or_else(|| "reviewed model manifest record is absent".to_owned())?;
    let texture = texture.ok_or_else(|| "reviewed texture manifest record is absent".to_owned())?;
    for output in model.outputs.iter().chain(texture.outputs.iter()) {
        let actual = acacia_asset::hash_file(&store.object_path(&output.object_sha256)).map_err(
            |error| {
                format!(
                    "hash published object for subasset {:?}: {error}",
                    output.subasset
                )
            },
        )?;
        if actual != output.object_sha256 {
            return Err(format!(
                "object for subasset {:?} observed digest {actual}, expected {}",
                output.subasset, output.object_sha256
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_mesh_projection(
    store: &ProjectImportStore,
    target: &acacia_asset::ImportTarget,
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

pub(super) fn validate_material_projection(
    store: &ProjectImportStore,
    target: &acacia_asset::ImportTarget,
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

pub(super) fn validate_hierarchy_projection(
    store: &ProjectImportStore,
    target: &acacia_asset::ImportTarget,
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
