use std::path::Path;

use acacia_api_desc::FieldType;

use super::*;
use acacia_api_manifest::{NATIVE_DATA_MANIFEST_FILE, NATIVE_MANIFEST_SCHEMA};

fn weapon_manifest() -> String {
    format!(
        r#"{{
    "schemaVersion": {schema},
    "types": [
        {{
            "fullName": "Game.Scripts.WeaponStatsData",
            "name": "WeaponStatsData",
            "typeId": 12237972924346918120,
            "fields": [
                {{ "name": "kind", "tomlKey": "kind", "type": {{ "kind": "string" }} }},
                {{ "name": "level", "tomlKey": "level", "type": {{ "kind": "i32" }} }},
                {{ "name": "power", "tomlKey": "power", "type": {{ "kind": "i32" }} }}
            ]
        }},
        {{
            "fullName": "Game.Scripts.DialogData",
            "name": "DialogData",
            "typeId": 14433825520200229556,
            "fields": [
                {{ "name": "kind", "tomlKey": "kind", "type": {{ "kind": "string" }} }},
                {{
                    "name": "lines",
                    "tomlKey": "lines",
                    "type": {{ "kind": "array", "element": {{ "kind": "string" }} }}
                }}
            ]
        }}
    ]
}}"#,
        schema = crate::project::DATA_MANIFEST_SCHEMA
    )
}

fn native_manifest(full_name: &str, name: &str) -> String {
    serde_json::json!({
        "schemaVersion": NATIVE_MANIFEST_SCHEMA,
        "types": [{
            "fullName": full_name,
            "name": name,
            "typeId": 90210,
            "fields": [{
                "name": "damage",
                "displayName": "damage",
                "ty": { "kind": "f32" },
                "defaultValue": 12.5,
                "visibility": {
                    "serializable": true,
                    "editorVisible": true,
                    "scriptVisible": true
                }
            }]
        }]
    })
    .to_string()
}

fn write_manifest(directory: &Path, file_name: &str, text: &str) {
    std::fs::write(directory.join(file_name), text).unwrap();
}

#[test]
fn loads_managed_and_native_manifests_into_one_lookup_space() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(directory.path(), DATA_MANIFEST_FILE, &weapon_manifest());
    write_manifest(
        directory.path(),
        NATIVE_DATA_MANIFEST_FILE,
        &native_manifest("mygame::WeaponStats", "mygame::WeaponStats"),
    );

    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    let managed = manifest.lookup("WeaponStatsData").unwrap();
    assert_eq!(managed.full_name, "Game.Scripts.WeaponStatsData");
    let native = manifest.lookup("mygame::WeaponStats").unwrap();
    assert_eq!(native.full_name, "mygame::WeaponStats");
    assert_eq!(native.fields[0].key, "damage");
    assert_eq!(native.fields[0].ty, FieldType::F32);
}

#[test]
fn loads_native_manifest_when_managed_manifest_is_missing() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(
        directory.path(),
        NATIVE_DATA_MANIFEST_FILE,
        &native_manifest("mygame::WeaponStats", "mygame::WeaponStats"),
    );

    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    assert!(manifest.lookup("mygame::WeaponStats").is_some());
    assert!(manifest.lookup("WeaponStatsData").is_none());
}

#[test]
fn loads_managed_manifest_when_native_manifest_is_missing() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(directory.path(), DATA_MANIFEST_FILE, &weapon_manifest());

    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    assert!(manifest.lookup("WeaponStatsData").is_some());
    assert!(manifest.lookup("mygame::WeaponStats").is_none());
}

#[test]
fn loads_empty_manifest_when_both_files_are_missing() {
    let directory = tempfile::tempdir().unwrap();

    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    assert!(manifest.is_empty());
    assert!(manifest.type_names().is_empty());
}

#[test]
fn native_type_name_round_trips_through_lookup() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(
        directory.path(),
        NATIVE_DATA_MANIFEST_FILE,
        &native_manifest("mygame::WeaponStats", "mygame::WeaponStats"),
    );
    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    let type_names = manifest.type_names();

    assert_eq!(type_names, ["mygame::WeaponStats"]);
    assert_eq!(
        manifest.lookup(&type_names[0]).unwrap().full_name,
        "mygame::WeaponStats"
    );
}

#[test]
fn a_native_type_named_after_a_managed_class_resolves_by_its_simple_name() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(
        directory.path(),
        NATIVE_DATA_MANIFEST_FILE,
        &native_manifest("Game.Items.Weapon", "Weapon"),
    );
    let manifest = DataAssetManifest::load(directory.path()).unwrap();

    assert_eq!(manifest.type_names(), ["Weapon"]);
    assert_eq!(manifest.lookup("Weapon").unwrap().full_name, "Game.Items.Weapon");
}

#[test]
fn managed_native_lookup_collision_is_a_hard_error() {
    let managed = &format!(
        r#"{{
        "schemaVersion": {schema},
        "types": [{{
            "fullName": "Game.Scripts.WeaponStats",
            "name": "WeaponStats",
            "typeId": 17,
            "fields": []
        }}]
    }}"#,
        schema = crate::project::DATA_MANIFEST_SCHEMA
    );
    let directory = tempfile::tempdir().unwrap();
    write_manifest(directory.path(), DATA_MANIFEST_FILE, managed);
    write_manifest(
        directory.path(),
        NATIVE_DATA_MANIFEST_FILE,
        &native_manifest("Mods.WeaponStats", "WeaponStats"),
    );

    let error = DataAssetManifest::load(directory.path()).unwrap_err();

    assert!(matches!(
        &error,
        DataManifestError::CrossLanguageCollision {
            key,
            managed_type,
            managed_manifest: DATA_MANIFEST_FILE,
            native_type,
            native_manifest: NATIVE_DATA_MANIFEST_FILE,
        } if key == "WeaponStats"
            && managed_type == "Game.Scripts.WeaponStats"
            && native_type == "Mods.WeaponStats"
    ));
    let message = error.to_string();
    for expected in [
        "Game.Scripts.WeaponStats",
        "Mods.WeaponStats",
        DATA_MANIFEST_FILE,
        NATIVE_DATA_MANIFEST_FILE,
    ] {
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn builtin_engine_schema_resolves_deep_header_with_bare_fields() {
    let deep_header = "Acacia.Engine.Rendering3D.AcaciaShadowFeatureAsset";
    let bare = builtin_engine_data_schema("AcaciaShadowFeatureAsset").unwrap();
    let deep = builtin_engine_data_schema(deep_header).unwrap();

    assert_eq!(deep.fields, bare.fields);
    assert_eq!(deep.full_name, deep_header);
}

#[test]
fn builtin_engine_schema_resolves_bare_header_with_original_full_name() {
    let bare_header = "AcaciaShadowFeatureAsset";
    let schema = builtin_engine_data_schema(bare_header).unwrap();

    assert_eq!(schema.full_name, bare_header);
}

#[test]
fn builtin_engine_schema_resolves_the_render_texture_catalog_key() {
    let schema = builtin_engine_data_schema("acacia.render.rendertexture").unwrap();

    assert_eq!(schema.full_name, "acacia.render.rendertexture");
    let keys: Vec<&str> = schema.fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["width", "height", "format"]);
}

#[test]
fn builtin_engine_schema_rejects_non_engine_qualified_header_collision() {
    assert!(builtin_engine_data_schema("Game.Scripts.AcaciaShadowFeatureAsset").is_none());
    assert!(builtin_engine_data_schema("Acacia.Editor.AcaciaShadowFeatureAsset").is_none());
}

#[test]
fn parses_scalar_schema_and_looks_up_by_short_and_full_name() {
    let manifest = DataAssetManifest::from_json(&weapon_manifest()).unwrap();
    assert!(!manifest.is_empty());

    let weapon = manifest.lookup("WeaponStatsData").unwrap();
    assert_eq!(weapon.full_name, "Game.Scripts.WeaponStatsData");
    assert_eq!(weapon.type_id, 12237972924346918120);
    let keys: Vec<&str> = weapon.fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["kind", "level", "power"]);
    assert_eq!(weapon.fields[0].ty, FieldType::String);
    assert_eq!(weapon.fields[1].ty, FieldType::I32);

    assert_eq!(
        manifest.lookup("Game.Scripts.WeaponStatsData").unwrap().name,
        "WeaponStatsData"
    );
}

#[test]
fn parses_array_field_type() {
    let manifest = DataAssetManifest::from_json(&weapon_manifest()).unwrap();
    let dialog = manifest.lookup("DialogData").unwrap();
    let lines = dialog.fields.iter().find(|field| field.key == "lines").unwrap();
    assert_eq!(
        lines.ty,
        FieldType::Array {
            element: Box::new(FieldType::String)
        }
    );
}

#[test]
fn unknown_type_header_is_absent() {
    let manifest = DataAssetManifest::from_json(&weapon_manifest()).unwrap();
    assert!(manifest.lookup("ArmorStatsData").is_none());
}

#[test]
fn type_names_lists_managed_headers_in_manifest_order() {
    let manifest = DataAssetManifest::from_json(&weapon_manifest()).unwrap();
    assert_eq!(
        manifest.type_names(),
        ["WeaponStatsData".to_string(), "DialogData".to_string()]
    );
    assert!(DataAssetManifest::default().type_names().is_empty());
}

#[test]
fn empty_manifest_default_is_empty() {
    assert!(DataAssetManifest::default().is_empty());
    assert!(DataAssetManifest::default().lookup("Anything").is_none());
}

#[test]
fn unsupported_version_is_rejected() {
    use crate::project::DATA_MANIFEST_SCHEMA;
    const UNSUPPORTED: u32 = DATA_MANIFEST_SCHEMA + 1;
    let json = format!(r#"{{"schemaVersion": {UNSUPPORTED}, "types": []}}"#);
    let error = DataAssetManifest::from_json(&json).unwrap_err();
    assert!(matches!(
        error,
        DataManifestError::UnsupportedVersion {
            manifest: DATA_MANIFEST_FILE,
            found: UNSUPPORTED,
            expected: DATA_MANIFEST_SCHEMA,
        }
    ));
    assert_eq!(
        error.to_string(),
        format!(
            "data manifest `{DATA_MANIFEST_FILE}`: unsupported version {UNSUPPORTED}; expected {DATA_MANIFEST_SCHEMA}"
        )
    );
}

#[test]
fn malformed_json_is_rejected() {
    let error = DataAssetManifest::from_json("not json").unwrap_err();
    assert!(matches!(
        error,
        DataManifestError::Parse {
            manifest: DATA_MANIFEST_FILE,
            ..
        }
    ));
}

#[test]
fn manifest_records_reject_unknown_fields() {
    for json in [
        &format!(
            r#"{{"schemaVersion":{schema},"types":[],"unexpected":true}}"#,
            schema = crate::project::DATA_MANIFEST_SCHEMA
        ),
        &format!(
            r#"{{"schemaVersion":{schema},"types":[{{"fullName":"G.Data","name":"Data","typeId":1,
            "fields":[],"unexpected":true}}]}}"#,
            schema = crate::project::DATA_MANIFEST_SCHEMA
        ),
        &format!(
            r#"{{"schemaVersion":{schema},"types":[{{"fullName":"G.Data","name":"Data","typeId":1,
            "fields":[{{"name":"value","tomlKey":"value",
            "type":{{"kind":"i32"}},"unexpected":true}}]}}]}}"#,
            schema = crate::project::DATA_MANIFEST_SCHEMA
        ),
    ] {
        assert!(matches!(
            DataAssetManifest::from_json(json),
            Err(DataManifestError::Parse {
                manifest: DATA_MANIFEST_FILE,
                ..
            })
        ));
    }
}

#[test]
fn parses_typed_and_bare_asset_ref_fields() {
    let json = &format!(
        r#"{{
        "schemaVersion": {schema},
        "types": [{{
            "fullName": "G.EnemyData",
            "name": "EnemyData",
            "typeId": 1,
            "fields": [
                {{
                    "name": "icon",
                    "tomlKey": "icon",
                    "type": {{
                        "kind": "assetRef",
                        "asset_type": {{
                            "id": "ca8a3842-6b76-5869-93c2-15a943395265",
                            "key": "Texture"
                        }}
                    }}
                }},
                {{
                    "name": "anything",
                    "tomlKey": "anything",
                    "type": {{ "kind": "assetRef", "asset_type": null }}
                }}
            ]
        }}]
    }}"#,
        schema = crate::project::DATA_MANIFEST_SCHEMA
    );
    let manifest = DataAssetManifest::from_json(json).unwrap();
    let fields = &manifest.lookup("EnemyData").unwrap().fields;

    match &fields[0].ty {
        FieldType::AssetRef {
            asset_type: Some(descriptor),
        } => assert_eq!(descriptor.key.as_str(), "Texture"),
        other => panic!("expected typed assetRef, got {other:?}"),
    }
    assert_eq!(fields[1].ty, FieldType::AssetRef { asset_type: None });
}

#[test]
fn enum_field_carries_variants() {
    let json = &format!(
        r#"{{
        "schemaVersion": {schema},
        "types": [{{
            "fullName": "G.LootData",
            "name": "LootData",
            "typeId": 1,
            "fields": [{{
                "name": "rarity",
                "tomlKey": "rarity",
                "type": {{ "kind": "enum", "variants": ["Common", "Rare", "Epic"] }}
            }}]
        }}]
    }}"#,
        schema = crate::project::DATA_MANIFEST_SCHEMA
    );
    let manifest = DataAssetManifest::from_json(json).unwrap();
    let rarity = &manifest.lookup("LootData").unwrap().fields[0];
    assert_eq!(
        rarity.ty,
        FieldType::Enum {
            variants: vec!["Common".to_string(), "Rare".to_string(), "Epic".to_string()],
            values: Vec::new(),
        }
    );
}
