use super::*;

use std::path::Path;

pub fn configure_import_store(renderer: &mut ViewportRenderer, project_root: &Path) {
    renderer
        .set_project_import_store(project_root.to_path_buf(), acacia_asset::ImportTarget::default())
        .unwrap();
}

pub fn record_import_output(project_root: &Path, id: AssetId, bytes: &[u8], type_name: &str) {
    let target = acacia_asset::ImportTarget::default();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    let outputs = vec![acacia_asset::ManifestOutput {
        asset_id: id,
        subasset: None,
        type_name: type_name.to_string(),
        object_sha256,
        dependencies: Vec::new(),
        references: Vec::new(),
    }];
    acacia_editor_test_support::import_registry::register_outputs(
        write.registry_mut(),
        &format!("assets/{id}.source"),
        &outputs,
    );
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    id,
                    acacia_asset::AssetKey::project(format!("assets/{id}.source")).unwrap(),
                    acacia_asset::hash_bytes(bytes),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "test.viewport",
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

/// A scaffold-style untextured unlit material, the shape `default.acaciadata`
/// carries.
pub const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlitmaterial\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

pub fn material_artifact(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

pub fn texture_artifact_1x1(pixel: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ATEX");
    bytes.extend_from_slice(&acacia_image::ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&acacia_image::ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&pixel);
    bytes
}

/// Author a one-node world whose `MeshRenderer` references `material_id`.
pub fn world_with_material_renderer(material_id: AssetId) -> NodeFile {
    let mut renderer_fields = acacia_binary::Table::new();
    renderer_fields.insert(
        "Material".to_string(),
        acacia_binary::Value::String(material_id.to_string()),
    );
    let mut components = acacia_binary::Table::new();
    components.insert("MeshRenderer".to_string(), acacia_binary::Value::Table(renderer_fields));
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "World".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Cube".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(Default::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}
