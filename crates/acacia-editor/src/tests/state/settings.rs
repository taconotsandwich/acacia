use super::*;

use crate::settings_fields::SettingsCategory;
use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection};

// -- Project-settings inspector target --------------------------------

fn settings_field(key: &str, label: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
    SettingsFieldDef {
        key: key.to_string(),
        label: label.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    }
}

/// A two-section "player"-like category plus a single-field "render_layers" category
/// (CSV) so tests exercise both the plain and indexed-CSV row paths.
fn sample_settings_categories() -> Vec<SettingsCategory> {
    let player = SettingsCategory::new(
        "player",
        "Player",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Window".to_string(),
                fields: vec![
                    settings_field("default_width", "Default Width", SettingsFieldType::Int),
                    settings_field("resizable", "Resizable", SettingsFieldType::Bool),
                ],
            }],
        },
    )
    .with_scope(SettingsScope::Player);
    let layers = SettingsCategory::new(
        "render_layers",
        "Layers",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Layers".to_string(),
                fields: vec![settings_field("layer_names", "Layer Names", SettingsFieldType::String)],
            }],
        },
    );
    vec![player, layers]
}

fn state_with_settings(project_dir: &std::path::Path) -> EditorState {
    let mut state = EditorState::default();
    state.set_project("Sample", project_dir.to_string_lossy().to_string(), "ready");
    state.set_settings_categories(sample_settings_categories());
    state
}

#[test]
fn project_settings_target_type_and_sections_from_schema() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state_with_settings(temp.path());
    state.select_project_settings();

    let snapshot = state.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert!(snapshot.inspector_target_id.is_empty());

    // One section per category (group = category label), in injection order.
    let titles: Vec<&str> = snapshot
        .inspector_sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert_eq!(titles, vec!["Player", "Layers"]);
    // No section is named "Asset" (the shell auto-promote guard).
    assert!(!titles.contains(&"Asset"));

    // The layers category expands into 32 indexed slot rows.
    let layer_rows: Vec<&InspectorField> = snapshot
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Layers")
        .collect();
    assert_eq!(layer_rows.len(), 32);
    assert_eq!(layer_rows[0].field_key, "render_layers/layer_names[0]");
    assert_eq!(layer_rows[3].field_key, "render_layers/layer_names[3]");
    // Settings rows carry no component, so they group as non-removable
    // sections, not removable components.
    assert!(layer_rows.iter().all(|field| field.component.is_empty()));
    // Each slot is an indexed row (array_index >= 0) but a *fixed-size* one,
    // so the inspector suppresses the move/remove structure strip: reordering
    // or deleting a layer slot is meaningless.
    assert!(
        layer_rows
            .iter()
            .enumerate()
            .all(|(index, field)| field.array_index == index as i32 && field.fixed_size)
    );
}

#[test]
fn project_settings_asset_ref_field_keeps_expected_asset_type() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    state.set_settings_categories(vec![SettingsCategory::new(
        "render_pipeline",
        "Graphics",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Camera Renderers".to_string(),
                fields: vec![settings_field(
                    "default_camera3d_renderer",
                    "Default Camera3D Renderer",
                    SettingsFieldType::AssetRef {
                        asset_type: Some("acacia.render.renderer3d".to_string()),
                    },
                )],
            }],
        },
    )]);
    state.select_project_settings();

    let snapshot = state.snapshot();
    let field = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "render_pipeline/default_camera3d_renderer")
        .expect("graphics default renderer field");
    assert_eq!(field.editor_kind, "asset");
    assert_eq!(field.asset_type.as_deref(), Some("acacia.render.renderer3d"));
}

#[test]
fn project_settings_value_merges_file_over_default_and_falls_back_when_absent() {
    let temp = tempfile::tempdir().unwrap();
    let settings_dir = temp.path().join("settings/player");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("player.acaciadata"), "default_width = 1280\n").unwrap();

    let mut state = state_with_settings(temp.path());
    state.select_project_settings();
    let fields = state.snapshot().inspector_fields;

    // File value is surfaced.
    let width = fields
        .iter()
        .find(|field| field.field_key == "player/default_width")
        .unwrap();
    assert_eq!(width.value, "1280");
    // Absent key falls back to empty (the schema carries no default).
    let resizable = fields
        .iter()
        .find(|field| field.field_key == "player/resizable")
        .unwrap();
    assert_eq!(resizable.value, "");
}

#[test]
fn selecting_node_after_settings_restores_node_inspector() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state_with_settings(temp.path());
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);

    state.select_project_settings();
    assert!(state.project_settings_target());

    state.select_node(&node_id);
    assert!(!state.project_settings_target());
    let snapshot = state.snapshot();
    assert_eq!(snapshot.inspector_target_type, "node");
    assert_eq!(snapshot.inspector_target_id, node_id);
}

#[test]
fn settings_target_survives_inspector_refresh() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state_with_settings(temp.path());
    state.select_project_settings();
    // A second snapshot (a refresh) still renders the settings sections.
    let _ = state.snapshot();
    let snapshot = state.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert_eq!(snapshot.inspector_sections.len(), 2);
}

/// With no user directories a user setting has nowhere to go: the edit fails
/// rather than writing it into the project.
#[test]
fn user_settings_without_user_directories_are_not_saved_in_the_project() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    state.set_settings_categories(vec![
        SettingsCategory::new(
            "grid",
            "Grid",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Grid".to_string(),
                    fields: vec![settings_field("size", "Size", SettingsFieldType::Int)],
                }],
            },
        )
        .with_scope(SettingsScope::User),
    ]);
    let error = crate::project::set_project_setting_journaled(&mut state, "grid/size", "4")
        .err()
        .unwrap();
    let crate::project::EditorProjectError::UserSettingsUnavailable(key) = &error else {
        panic!("{error}");
    };
    assert_eq!(key, "grid");
    assert!(
        std::fs::read_dir(temp.path()).unwrap().next().is_none(),
        "nothing is written into the project"
    );
}

#[test]
fn project_settings_resolve_provider_defaults_under_authored_values() {
    let temp = tempfile::tempdir().unwrap();
    let mut player_defaults = acacia_binary::Table::new();
    player_defaults.insert("default_width".into(), acacia_binary::Value::Integer(1280));
    player_defaults.insert("resizable".into(), acacia_binary::Value::Boolean(true));
    let mut nested_default = acacia_binary::Table::new();
    nested_default.insert("near".into(), acacia_binary::Value::Float(0.1));
    nested_default.insert("far".into(), acacia_binary::Value::Float(500.0));
    player_defaults.insert("clip".into(), acacia_binary::Value::Table(nested_default));

    let mut layer_defaults = acacia_binary::Table::new();
    layer_defaults.insert("layer_names".into(), acacia_binary::Value::String("Default,UI".into()));

    let categories = vec![
        SettingsCategory::new(
            "player",
            "Player",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Window".to_string(),
                    fields: vec![
                        settings_field("default_width", "Default Width", SettingsFieldType::Int),
                        settings_field("resizable", "Resizable", SettingsFieldType::Bool),
                        settings_field(
                            "clip",
                            "Clip",
                            SettingsFieldType::Record {
                                fields: vec![
                                    settings_field("near", "Near", SettingsFieldType::Float),
                                    settings_field("far", "Far", SettingsFieldType::Float),
                                ],
                            },
                        ),
                    ],
                }],
            },
        )
        .with_scope(SettingsScope::Player)
        .with_defaults(player_defaults),
        SettingsCategory::new(
            "render_layers",
            "Layers",
            SettingsSchema {
                sections: vec![SettingsSection {
                    title: "Layers".to_string(),
                    fields: vec![settings_field("layer_names", "Layer Names", SettingsFieldType::String)],
                }],
            },
        )
        .with_defaults(layer_defaults),
        crate::editor_preferences::settings_category(),
    ];

    let mut state = EditorState::default();
    state.set_project("Sample", temp.path().to_string_lossy().to_string(), "ready");
    state.set_settings_categories(categories);
    state.select_project_settings();

    // Unset keys resolve to their provider defaults without any file on disk.
    assert_eq!(state.project_setting("player/default_width").as_deref(), Some("1280"));
    assert_eq!(state.project_setting("player/resizable").as_deref(), Some("true"));
    assert_eq!(state.project_setting("player/clip.near").as_deref(), Some("0.1"));
    assert_eq!(state.project_setting("player/clip.far").as_deref(), Some("500"));
    assert_eq!(
        state.project_setting("render_layers/layer_names[0]").as_deref(),
        Some("Default")
    );
    assert_eq!(
        state.project_setting("render_layers/layer_names[1]").as_deref(),
        Some("UI")
    );
    assert_eq!(state.project_setting("editor/auto_refresh").as_deref(), Some("true"));

    // Authored values override defaults, including nested record leaves and false booleans,
    // while sibling unset keys keep their defaults.
    let player_dir = temp.path().join("settings/player");
    std::fs::create_dir_all(&player_dir).unwrap();
    std::fs::write(
        player_dir.join("player.acaciadata"),
        "resizable = false\n\n[clip]\nnear = 0.5\n",
    )
    .unwrap();

    assert_eq!(state.project_setting("player/default_width").as_deref(), Some("1280"));
    assert_eq!(state.project_setting("player/resizable").as_deref(), Some("false"));
    assert_eq!(state.project_setting("player/clip.near").as_deref(), Some("0.5"));
    assert_eq!(state.project_setting("player/clip.far").as_deref(), Some("500"));
}
