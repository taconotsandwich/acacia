use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{ImportRecord, ImportTarget, ManifestOutput, ProjectImportStore, hash_bytes};
use acacia_core::AssetId;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

pub const CRATE_SOURCE_ID: u128 = 0x801;
pub const KNOB_SOURCE_ID: u128 = 0x802;

pub fn write_fragment_manifest(
    project_root: &std::path::Path,
    source_path: &str,
    source_id: AssetId,
    asset_id: AssetId,
    bytes: &[u8],
) {
    write_manifest_output(
        project_root,
        source_path,
        source_id,
        asset_id,
        Some("node.acacia"),
        "acacia.node.nodeasset",
        bytes,
    );
}

pub fn write_manifest_output(
    project_root: &std::path::Path,
    source_path: &str,
    source_id: AssetId,
    asset_id: AssetId,
    subasset: Option<&str>,
    type_name: &str,
    bytes: &[u8],
) {
    let target = ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{asset_id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    let outputs = match subasset {
        Some(fragment) => vec![
            ManifestOutput {
                asset_id: source_id,
                subasset: None,
                type_name: "acacia.asset.model".to_string(),
                object_sha256: object_sha256.clone(),
                dependencies: Vec::new(),
                references: Vec::new(),
            },
            ManifestOutput {
                asset_id,
                subasset: Some(fragment.to_string()),
                type_name: type_name.to_string(),
                object_sha256,
                dependencies: Vec::new(),
                references: Vec::new(),
            },
        ],
        None => vec![ManifestOutput {
            asset_id,
            subasset: None,
            type_name: type_name.to_string(),
            object_sha256,
            dependencies: Vec::new(),
            references: Vec::new(),
        }],
    };
    acacia_editor_test_support::import_registry::register_outputs(write.registry_mut(), source_path, &outputs);
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    source_id,
                    acacia_asset::AssetKey::project(source_path).unwrap(),
                    hash_bytes(bytes),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.model",
                    "1",
                    "test",
                    "test-package",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs,
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

pub fn compiled_unlit_material(base_color: [f32; 4]) -> Vec<u8> {
    let source = format!(
        "type = \"acacia.material.unlitmaterial\"\n\nbase_color = [{}, {}, {}, {}]\nalpha_mode = \"opaque\"\n",
        base_color[0], base_color[1], base_color[2], base_color[3]
    );
    let value = toml::from_str::<acacia_binary::Value>(&source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

/// Encode one component entry in the CANONICAL storage form the model
/// importer's emitter writes (`node_build.rs::stable_component_payload`).
pub fn canonical_component_entry(
    component_key: &str,
    fields: &[(&str, acacia_binary::Value)],
) -> (String, acacia_binary::Value) {
    let key = DescriptorKey::new(component_key).expect("valid component key");
    let mut encoded = acacia_binary::Table::new();
    for (field_path, value) in fields {
        encoded.insert(
            FieldId::from_component_field(&key, field_path).to_string(),
            value.clone(),
        );
    }
    let mut payload = acacia_binary::Table::new();
    payload.insert(
        acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
        acacia_binary::Value::Table(encoded),
    );
    (key.descriptor_id().to_string(), acacia_binary::Value::Table(payload))
}

pub fn canonical_mesh_components(mesh_id: AssetId, material_id: AssetId) -> acacia_binary::Table {
    let mut components = acacia_binary::Table::new();
    let (filter_key, filter_payload) = canonical_component_entry(
        "acacia.render3d.MeshFilter",
        &[("Mesh", acacia_binary::Value::String(mesh_id.to_string()))],
    );
    components.insert(filter_key, filter_payload);
    let (renderer_key, renderer_payload) = canonical_component_entry(
        "acacia.render3d.MeshRenderer",
        &[
            ("Material", acacia_binary::Value::String(material_id.to_string())),
            ("SortLayer", acacia_binary::Value::Integer(0)),
            ("SortOrder", acacia_binary::Value::Integer(0)),
            ("ShadowCastingMode", acacia_binary::Value::String("On".into())),
            ("ReceiveShadows", acacia_binary::Value::Boolean(true)),
        ],
    );
    components.insert(renderer_key, renderer_payload);
    components
}

pub fn node_3d(id: u128, name: &str, parent: Option<u128>, components: acacia_binary::Table) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components,
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

/// The emitter-shaped crate fragment: a bare root, a Crate cube, and a Knob
/// sphere child at +1Y, all components stored canonically.
pub fn canonical_crate_fragment(
    crate_mesh: AssetId,
    crate_material: AssetId,
    knob_mesh: AssetId,
    knob_material: AssetId,
) -> NodeFile {
    let mut knob = node_3d(
        KNOB_SOURCE_ID,
        "Knob",
        Some(CRATE_SOURCE_ID),
        canonical_mesh_components(knob_mesh, knob_material),
    );
    knob.transform_3d = Some(TransformData3D {
        position: [0.0, 1.0, 0.0],
        ..TransformData3D::default()
    });
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x800),
            name: "crate".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x810, "crate", None, acacia_binary::Table::new()),
            node_3d(
                CRATE_SOURCE_ID,
                "Crate",
                Some(0x810),
                canonical_mesh_components(crate_mesh, crate_material),
            ),
            knob,
        ],
    }
}

#[cfg(feature = "animation3d-test-support")]
pub mod animation;
