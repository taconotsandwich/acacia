use super::*;
use crate::state::Node;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, FieldType,
};

#[test]
fn editor_session_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<EditorSession>();
}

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

#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
#[path = "animation_inspection.rs"]
mod animation_inspection;
#[path = "architecture.rs"]
mod architecture;
#[path = "asset_history.rs"]
mod asset_history;
mod camera_asset_fields;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
mod camera_renderers;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "clip_preview.rs"]
mod clip_preview;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "clip_source.rs"]
mod clip_source;
#[path = "data_collections.rs"]
mod data_collections;
#[path = "editing.rs"]
mod editing;
#[path = "extensions.rs"]
mod extensions;
#[path = "import_diagnostics.rs"]
mod import_diagnostics;
#[path = "input_assets.rs"]
mod input_assets;
#[path = "input_settings.rs"]
mod input_settings;
#[path = "jobs_assets.rs"]
mod jobs_assets;
#[path = "jobs_build.rs"]
mod jobs_build;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "montage_preview.rs"]
mod montage_preview;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "motion_database.rs"]
mod motion_database;
#[path = "play.rs"]
mod play;
#[path = "play_frames.rs"]
mod play_frames;
#[path = "play_history.rs"]
mod play_history;
#[path = "play_inspection.rs"]
mod play_inspection;
#[path = "play_node_actions.rs"]
mod play_node_actions;
#[path = "play_world.rs"]
mod play_world;
#[path = "presets.rs"]
mod presets;
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-timeline"
))]
#[path = "preview_rules.rs"]
mod preview_rules;
#[path = "preview_sessions.rs"]
mod preview_sessions;
#[path = "project_context.rs"]
mod project_context;
#[path = "project_import_service.rs"]
mod project_import_service;
#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "retarget_preview.rs"]
mod retarget_preview;
#[path = "settings_animation.rs"]
mod settings_animation;
#[cfg(all(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph"
))]
#[path = "sprite_preview_inspection.rs"]
mod sprite_preview_inspection;
#[path = "workflows_nodes.rs"]
mod workflows_nodes;

fn audio_listener_session() -> (EditorSession, String) {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "volume",
        "Volume",
        FieldType::F32
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Audio Core");
    let mut listener = acacia_binary::Table::new();
    listener.insert("volume".to_string(), acacia_binary::Value::Float(1.0));
    node.components.insert(
        "AudioListener".to_string(),
        acacia_binary::Value::Table(listener),
    );

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);

    let mut session = EditorSession::from_state(state);
    session.select_node(&node_id);
    (session, node_id)
}

fn transform_session() -> (EditorSession, String) {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");

    let mut state = EditorState::default();
    state.set_nodes(vec![node]);

    let mut session = EditorSession::from_state(state);
    session.select_node(&node_id);
    (session, node_id)
}

/// A two-component manifest mirroring the preset path's needs. `create_project`
/// supplies a world document + default world but no component manifest (the
/// shell/CLI inject the built-in manifest at startup), so preset tests must
/// register the descriptors they reference here.
fn preset_session() -> (EditorSession, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        acacia_api_desc::component_descriptor!(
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
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_component_manifest(manifest);
    let before = session.snapshot().nodes.len();
    (session, before)
}

fn preset_session_with_temp_dir() -> (tempfile::TempDir, EditorSession, usize) {
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        acacia_api_desc::component_descriptor!(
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
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_component_manifest(manifest);
    let before = session.snapshot().nodes.len();
    (temp, session, before)
}

fn player_settings_categories() -> Vec<crate::settings_fields::SettingsCategory> {
    use acacia_app::{
        SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection,
    };
    vec![
        crate::settings_fields::SettingsCategory::new(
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
        .with_scope(SettingsScope::Player),
    ]
}

mod asset_browser;

#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline_authoring.rs"]
mod timeline_authoring;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline_gestures.rs"]
mod timeline_gestures;
#[cfg(feature = "editor-package-acacia-timeline")]
#[path = "timeline_golden.rs"]
mod timeline_golden;
