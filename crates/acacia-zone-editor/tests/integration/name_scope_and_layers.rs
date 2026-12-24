//! Tests for pure-Rust `ZoneNameScopeProvider` picking/diagnostics and `ZoneLayers` bitmasks.

use std::path::Path;

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldAttribute, FieldType,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_app::{
    SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection, ZoneLayerSettings,
};
use acacia_core::{SettingBlend, SettingField, SettingSchema, SettingValue, SettingValueKind};
use acacia_editor::project::{create_project_into_state, set_project_setting_journaled};
use acacia_editor::session::EditorSession;
use acacia_editor::settings_fields::SettingsCategory;
use acacia_editor::state::{EditorState, Node};
use acacia_zone::{ZoneLayerMask, ZoneResolveMode};
use acacia_zone_editor::layers::{ZONE_LAYERS_CATEGORY, ZONE_LAYERS_SETTINGS_PATH, ZoneLayerCatalog};
use acacia_zone_editor::name_scope::{
    ZoneNameChoice, ZoneNameDiagnostic, ZoneNameScopeProvider, diagnose_target, resolve_choices,
};
use acacia_zone_editor::profile::inspector::inspector_fields_with_providers;

fn bus_choices(_project_dir: &Path) -> Vec<ZoneNameChoice> {
    vec![
        ZoneNameChoice::new("bus.sfx", "SFX Bus").with_detail("SFX"),
        ZoneNameChoice::new("bus.ambience", "Ambience Bus").with_detail("Ambience"),
    ]
}

const BUS_PROVIDER: ZoneNameScopeProvider = ZoneNameScopeProvider {
    package: "acacia-audio-spatial-test",
    scope: "audio.bus",
    choices: bus_choices,
};

fn schema_with_name_scope(scope: &str) -> SettingSchema {
    let field = SettingField::new(
        "bus".to_string(),
        SettingValueKind::NameReference,
        SettingValue::NameReference("bus.sfx".to_string()),
        SettingBlend::Step,
        "Output Bus".to_string(),
        String::new(),
        None,
        Vec::new(),
        None,
        Some(scope.to_string()),
        Vec::new(),
    )
    .expect("valid NameReference field schema");
    SettingSchema {
        type_name: "Test.ScopedAudio".to_string(),
        fields: vec![field],
    }
}

fn write_managed_schema(project_dir: &Path, schema: &SettingSchema) {
    let json = serde_json::json!({
        "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
        "schemas": [{
            "typeName": schema.type_name,
            "resolveMode": ZoneResolveMode::Ordered,
            "fields": schema.fields.iter().map(|f| {
                serde_json::json!({
                    "name": f.name,
                    "valueKind": f.value_kind,
                    "blend": f.blend,
                    "label": f.label,
                    "units": f.units,
                    "range": f.range,
                    "enumValues": f.enum_values,
                    "assetType": f.asset_type,
                    "nameScope": f.name_scope,
                })
            }).collect::<Vec<_>>()
        }]
    });
    let dir = acacia_paths::editor_scripts_native_dir(project_dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zone_schema_manifest.json"),
        serde_json::to_vec_pretty(&json).unwrap(),
    )
    .unwrap();
}

fn zone_layers_category() -> SettingsCategory {
    SettingsCategory::new(
        ZONE_LAYERS_CATEGORY,
        "Zone Layers",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Zone Layers".to_string(),
                fields: vec![SettingsFieldDef {
                    key: "layer_names".to_string(),
                    label: "Layer Names".to_string(),
                    field_type: SettingsFieldType::String,
                    tooltip: None,
                    range: None,
                    variants: None,
                }],
            }],
        },
    )
    .with_scope(SettingsScope::Project)
}

#[test]
fn name_scope_provider_drives_picker_choices_missing_target_diagnostics_and_text_fallback() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let _ = EditorSession::create_project(&project_dir, None).unwrap();

    write_managed_schema(&project_dir, &schema_with_name_scope("audio.bus"));
    let profile_path = project_dir.join("assets/zones/audio_zone.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "Test.ScopedAudio"
fields = [{ name = "bus", overrides = true, value = "bus.deleted" }]
"#,
    )
    .unwrap();

    let providers = [BUS_PROVIDER];
    let (has_provider, choices) = resolve_choices(&providers, Some(&project_dir), "audio.bus");
    assert!(has_provider);
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].value, "bus.ambience");
    assert_eq!(choices[1].value, "bus.sfx");

    assert_eq!(
        diagnose_target(&providers, Some(&project_dir), Some("audio.bus"), "bus.sfx"),
        ZoneNameDiagnostic::Valid {
            scope: "audio.bus".to_string(),
        }
    );
    let missing_diag = diagnose_target(&providers, Some(&project_dir), Some("audio.bus"), "bus.deleted");
    assert!(matches!(missing_diag, ZoneNameDiagnostic::MissingTarget { .. }));

    // Registered scope turns field into "enum" and surfaces missing-target diagnostic.
    let rows_with_provider = inspector_fields_with_providers(&project_dir, &profile_path, &providers);
    let bus_row = rows_with_provider
        .iter()
        .find(|row| row.field_key == "zone.value:Test.ScopedAudio:bus")
        .expect("bus field row");
    assert_eq!(bus_row.editor_kind, "enum");
    assert_eq!(bus_row.option_values, vec!["bus.ambience", "bus.sfx"]);
    assert!(
        rows_with_provider
            .iter()
            .any(|row| row.name.contains("[Diagnostic]") && row.value.contains("bus.deleted")),
        "expected missing-target diagnostic row, got: {rows_with_provider:?}"
    );

    // Unregistered scope falls back cleanly to plain editable "text" without missing diagnostics.
    let rows_without_provider = inspector_fields_with_providers(&project_dir, &profile_path, &[]);
    let fallback_row = rows_without_provider
        .iter()
        .find(|row| row.field_key == "zone.value:Test.ScopedAudio:bus")
        .expect("bus fallback row");
    assert_eq!(fallback_row.editor_kind, "text");
    assert!(
        !rows_without_provider
            .iter()
            .any(|row| row.name.contains("[Diagnostic]"))
    );
}

#[test]
fn zone_layers_project_settings_and_inspector_attribute_resolve_named_32bit_masks() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let mut state = EditorState::default();
    let (_info, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    state.set_settings_categories(vec![zone_layers_category()]);

    // Indexed CSV writes slot 0 = Combat, slot 1 = Stealth, slot 4 = Underwater via ZoneLayerSettings validation.
    set_project_setting_journaled(&mut state, "zone_layers/layer_names[0]", "Combat").expect("slot 0");
    set_project_setting_journaled(&mut state, "zone_layers/layer_names[1]", "Stealth").expect("slot 1");
    set_project_setting_journaled(&mut state, "zone_layers/layer_names[4]", "Underwater").expect("slot 4");

    // Exceeding 32 layer slots must be rejected before writing.
    let too_many = (0..33).map(|i| format!("L{i}")).collect::<Vec<_>>().join(",");
    assert!(set_project_setting_journaled(&mut state, "zone_layers/layer_names", &too_many).is_err());

    let settings_file = project_dir.join(ZONE_LAYERS_SETTINGS_PATH);
    assert!(settings_file.is_file());

    let catalog = ZoneLayerCatalog::load(Some(&project_dir));
    assert_eq!(catalog.slot_name(0), Some("Combat"));
    assert_eq!(catalog.slot_name(1), Some("Stealth"));
    assert_eq!(catalog.slot_name(2), None);
    assert_eq!(catalog.slot_name(4), Some("Underwater"));

    let mask = ZoneLayerMask::new((1 << 0) | (1 << 4));
    assert_eq!(catalog.format_mask(mask), "Combat, Underwater (0x00000011)");
    assert_eq!(catalog.parse_mask("Combat, Underwater").unwrap(), mask);
    assert_eq!(catalog.parse_mask("0x11").unwrap(), mask);
    assert_eq!(catalog.parse_mask("all").unwrap(), ZoneLayerMask::ALL);
    assert_eq!(catalog.parse_mask("none").unwrap(), ZoneLayerMask::NONE);
    assert!(catalog.parse_mask("NonexistentLayer").is_err());

    let default_catalog = ZoneLayerCatalog::from_settings(&ZoneLayerSettings::default());
    assert_eq!(default_catalog.slot_name(0), Some("Default"));

    // Verify `#[inspector(ZoneLayers)]` populates the 32 layer slot names in node inspection.
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.ZoneProbe").unwrap(),
        "ZoneProbe",
        "Zone Probe",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut layers_field = acacia_api_desc::field_descriptor!("zone_layers", "Zone Layers", FieldType::U32);
    layers_field.attributes.push(FieldAttribute::marker("ZoneLayers"));
    descriptor.fields.push(layers_field);

    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    let mut probe_state = EditorState::default();
    probe_state.set_project("project", project_dir.display().to_string(), "ready");
    probe_state.set_component_manifest(manifest);
    let mut node = Node::new("probe-node", "Probe");
    node.components.insert(
        "ZoneProbe".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "zone_layers".to_string(),
            acacia_binary::Value::Integer(i64::from(mask.value())),
        )])),
    );
    probe_state.set_nodes(vec![node]);
    probe_state.select_node("probe-node");
    let snap = probe_state.snapshot();
    let inspected_layers = snap
        .inspector_fields
        .iter()
        .find(|row| row.field_key == "zone_layers")
        .expect("ZoneLayers row");
    assert_eq!(inspected_layers.enum_variants.len(), 32);
    assert_eq!(inspected_layers.enum_variants[0], "Combat");
    assert_eq!(inspected_layers.enum_variants[1], "Stealth");
    assert_eq!(inspected_layers.enum_variants[4], "Underwater");

    let _ = service.shutdown();
}
