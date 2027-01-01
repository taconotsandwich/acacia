use std::fs;

use acacia_editor_protocol::EditorRegistry;
use acacia_zone_editor::name_scope::{ZoneNameDiagnostic, ZoneNameScopeProvider, diagnose_target, resolve_choices};
use acacia_zone_editor::profile::inspector::inspector_fields_with_providers;

use crate::mixer::bus_scope::{AUDIO_BUS_NAME_SCOPE, AUDIO_BUS_SCOPE, project_audio_bus_choices};

#[test]
fn register_adds_audio_bus_name_scope_provider() {
    let mut registry = EditorRegistry::default();
    crate::register(&mut registry);
    assert!(registry.entries::<ZoneNameScopeProvider>().iter().any(|provider| {
        provider.package == AUDIO_BUS_NAME_SCOPE.package && provider.scope == AUDIO_BUS_NAME_SCOPE.scope
    }));
}

#[test]
fn project_audio_bus_choices_enumerate_master_and_authored_buses() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = EditorRegistry::default();
    crate::register(&mut registry);
    let providers = registry.entries::<ZoneNameScopeProvider>();

    let (has_empty, empty_choices) = resolve_choices(providers, Some(dir.path()), AUDIO_BUS_SCOPE);
    assert!(has_empty);
    assert_eq!(empty_choices.len(), 1);
    assert_eq!(empty_choices[0].value, "Master");

    let mixer_path = dir
        .path()
        .join(acacia_audio_session_editor::document::MIXER_SETTINGS_PATH);
    fs::create_dir_all(mixer_path.parent().unwrap()).unwrap();
    fs::write(
        &mixer_path,
        r#"type = "acacia.audio.audiomixersettings"

[master]
volume_db = 0.0

[[buses]]
name = "ReverbHall"

[[buses]]
name = "Music"
"#,
    )
    .unwrap();

    let (has_provider, choices) = resolve_choices(providers, Some(dir.path()), AUDIO_BUS_SCOPE);
    assert!(has_provider);
    let values: Vec<&str> = choices.iter().map(|entry| entry.value.as_str()).collect();
    assert_eq!(values, vec!["Master", "Music", "ReverbHall"]);
    assert!(
        choices
            .iter()
            .any(|entry| entry.value == "ReverbHall" && entry.detail.contains("bus 1"))
    );
    assert_eq!(project_audio_bus_choices(dir.path()).len(), 3);
}

#[test]
fn zone_profile_reverb_send_uses_audio_bus_picker_and_reports_missing_target() {
    let dir = tempfile::tempdir().unwrap();
    let mixer_path = dir
        .path()
        .join(acacia_audio_session_editor::document::MIXER_SETTINGS_PATH);
    fs::create_dir_all(mixer_path.parent().unwrap()).unwrap();
    fs::write(
        &mixer_path,
        r#"type = "acacia.audio.audiomixersettings"

[[buses]]
name = "Cathedral"
"#,
    )
    .unwrap();

    let native_dir = dir.path().join("build/scripts-native");
    fs::create_dir_all(&native_dir).unwrap();
    let schema_json = serde_json::json!({
        "schemaVersion": acacia_zone_editor::MANAGED_ZONE_MANIFEST_SCHEMA,
        "schemas": [{
            "typeName": "acacia.audio.ReverbSend",
            "resolveMode": "Normalized",
            "fields": [{
                "name": "bus",
                "valueKind": "NameReference",
                "blend": "Step",
                "label": "Bus",
                "units": "",
                "range": null,
                "enumValues": [],
                "assetType": null,
                "nameScope": AUDIO_BUS_SCOPE,
            }]
        }]
    });
    fs::write(
        native_dir.join("zone_schema_manifest.json"),
        serde_json::to_vec_pretty(&schema_json).unwrap(),
    )
    .unwrap();

    assert_eq!(
        diagnose_target(
            &[AUDIO_BUS_NAME_SCOPE],
            Some(dir.path()),
            Some(AUDIO_BUS_SCOPE),
            "Cathedral"
        ),
        ZoneNameDiagnostic::Valid {
            scope: AUDIO_BUS_SCOPE.to_string(),
        }
    );
    assert_eq!(
        diagnose_target(
            &[AUDIO_BUS_NAME_SCOPE],
            Some(dir.path()),
            Some(AUDIO_BUS_SCOPE),
            "DeletedBus"
        ),
        ZoneNameDiagnostic::MissingTarget {
            scope: AUDIO_BUS_SCOPE.to_string(),
            target: "DeletedBus".to_string(),
        }
    );

    let profile_path = dir.path().join("reverb.acaciadata");
    fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "acacia.audio.ReverbSend"
fields = [{ name = "bus", overrides = true, value = "DeletedBus" }]
"#,
    )
    .unwrap();

    let mut registry = EditorRegistry::default();
    crate::register(&mut registry);
    let providers = registry.entries::<ZoneNameScopeProvider>();
    let rows = inspector_fields_with_providers(dir.path(), &profile_path, providers);
    let bus_row = rows
        .iter()
        .find(|row| row.field_key == "zone.value:acacia.audio.ReverbSend:bus")
        .expect("Bus field row should exist on ReverbSend");
    assert_eq!(bus_row.editor_kind, "enum");
    assert_eq!(
        bus_row.option_values,
        vec!["Cathedral".to_string(), "Master".to_string()]
    );
    let diagnostic_row = rows
        .iter()
        .find(|row| row.name.contains("[Diagnostic]") && row.value.contains("DeletedBus"))
        .expect("MissingTarget diagnostic row should be emitted for DeletedBus");
    assert!(diagnostic_row.value.contains("DeletedBus"), "{}", diagnostic_row.value);
}
