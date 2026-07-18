use super::*;
use crate::state::Node;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, FieldDescriptor, FieldType,
};

fn enable_test_engine_package(project_dir: &std::path::Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

#[path = "tests/architecture.rs"]
mod architecture;
#[path = "tests/asset_history.rs"]
mod asset_history;
#[path = "tests/editing.rs"]
mod editing;
#[path = "tests/import_lock.rs"]
mod import_lock;
#[path = "tests/jobs_assets.rs"]
mod jobs_assets;
#[path = "tests/jobs_build.rs"]
mod jobs_build;
#[path = "tests/presets.rs"]
mod presets;
#[path = "tests/settings_animation.rs"]
mod settings_animation;
#[path = "tests/workflows_nodes.rs"]
mod workflows_nodes;

fn audio_listener_service() -> (EditorService, String) {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Audio Core");
    let mut listener = toml::Table::new();
    listener.insert("volume".to_string(), toml::Value::Float(1.0));
    node.components
        .insert("AudioListener".to_string(), toml::Value::Table(listener));

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);

    let mut service = EditorService::from_state(state);
    service.select_node(&node_id);
    (service, node_id)
}

fn transform_service() -> (EditorService, String) {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");

    let mut state = EditorState::default();
    state.set_nodes(vec![node]);

    let mut service = EditorService::from_state(state);
    service.select_node(&node_id);
    (service, node_id)
}

/// A two-component manifest mirroring the preset path's needs. `create_project`
/// supplies a world document + default world but no component manifest (the
/// shell/CLI inject the built-in manifest at startup), so preset tests must
/// register the descriptors they reference here.
fn preset_service() -> (EditorService, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        ComponentDescriptor::new(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshFilter3D", "MeshFilter3D"));
    manifest.components.push(descriptor(
        "acacia.render3d.MeshRenderer3D",
        "MeshRenderer3D",
    ));

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_component_manifest(manifest);
    let before = service.snapshot().nodes.len();
    (service, before)
}

fn preset_service_with_temp_dir() -> (tempfile::TempDir, EditorService, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        ComponentDescriptor::new(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshFilter3D", "MeshFilter3D"));
    manifest.components.push(descriptor(
        "acacia.render3d.MeshRenderer3D",
        "MeshRenderer3D",
    ));

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.set_component_manifest(manifest);
    let before = service.snapshot().nodes.len();
    (temp, service, before)
}

fn player_settings_categories() -> Vec<crate::settings_fields::SettingsCategory> {
    use acacia_app::{
        SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection,
    };
    vec![crate::settings_fields::SettingsCategory::new(
        "player",
        "Player",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Window".to_string(),
                fields: vec![SettingsFieldDef {
                    key: "default_width".to_string(),
                    label: "Default Width".to_string(),
                    field_type: SettingsFieldType::Int,
                    tooltip: None,
                    range: None,
                    variants: None,
                }],
            }],
        },
    )
    .with_scope(SettingsScope::Player)]
}
