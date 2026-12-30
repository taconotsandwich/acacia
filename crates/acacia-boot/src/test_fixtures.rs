use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use acacia_binary::{Table, Value};
use acacia_core::{DevicePreference, SoftwareAdapterPolicy};
use acacia_loader::ContentImageBuilder;
use acacia_loader::binary_manifest::{self, GraphicsManifest, RendererManifest, RuntimeManifest};
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, SerializedReferenceTable};

pub fn runtime_manifest(settings: Vec<String>, startup_node: Option<&str>) -> RuntimeManifest {
    RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: "Boot Test".to_string(),
        save_name: "boot-test".to_string(),
        startup_world: None,
        startup_node_bin: startup_node.map(str::to_string),
        engine_packages: Vec::new(),
        project_settings: settings,
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Performance,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 0,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        launch: Vec::new(),
        renderers: RendererManifest::default(),
    }
}

pub fn node_bytes(script: Option<(&str, Table)>) -> Vec<u8> {
    let mut scripts = Table::new();
    if let Some((name, fields)) = script {
        scripts.insert(name.to_string(), Value::Table(fields));
    }
    let file = NodeFile {
        header: NodeHeader {
            id: "67ff999e-315d-4f00-8a94-9c6295f38891"
                .parse()
                .expect("fixture node id should parse"),
            name: "Boot Fixture".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: "86c19574-635e-461d-9bf6-bfa35755c39e"
                .parse()
                .expect("fixture entity id should parse"),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: Table::new(),
            scripts,
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };
    acacia_node::binary::write::write_binary(&file).expect("fixture node should encode")
}

pub fn content_image(manifest: RuntimeManifest, settings: &[(&str, Table)], node: Option<(&str, Vec<u8>)>) -> Vec<u8> {
    let mut builder =
        ContentImageBuilder::new(binary_manifest::encode(&manifest).expect("fixture manifest should encode"));
    for (path, table) in settings {
        builder
            .add_setting(
                (*path).to_string(),
                acacia_binary::binary_value::encode(&Value::Table(table.clone()))
                    .expect("fixture setting should encode"),
            )
            .expect("fixture setting should be accepted");
    }
    if let Some((path, bytes)) = node {
        builder
            .add_node(path.to_string(), bytes)
            .expect("fixture node should be accepted");
    }
    builder.encode().expect("fixture image should encode")
}

pub fn scripted_content_image(script_name: &str, fields: Table) -> Vec<u8> {
    content_image(
        runtime_manifest(Vec::new(), Some("nodes/main.bin")),
        &[],
        Some(("nodes/main.bin", node_bytes(Some((script_name, fields))))),
    )
}

pub fn scripted_content_image_with_u32_field(script_name: &str, field_name: &str, value: u32) -> Vec<u8> {
    let mut fields = Table::new();
    fields.insert(field_name.to_string(), Value::Integer(i64::from(value)));
    scripted_content_image(script_name, fields)
}

pub fn scripted_content_image_with_u32_field_and_setting_i64(
    script_name: &str,
    field_name: &str,
    value: u32,
    setting_path: &str,
    setting_field: &str,
    setting_value: i64,
) -> Vec<u8> {
    let mut fields = Table::new();
    fields.insert(field_name.to_string(), Value::Integer(i64::from(value)));
    let mut setting = Table::new();
    setting.insert(setting_field.to_string(), Value::Integer(setting_value));
    content_image(
        runtime_manifest(vec![setting_path.to_string()], Some("nodes/main.bin")),
        &[(setting_path, setting)],
        Some(("nodes/main.bin", node_bytes(Some((script_name, fields))))),
    )
}

pub fn empty_content_image() -> Vec<u8> {
    content_image(runtime_manifest(Vec::new(), None), &[], None)
}
