use super::*;

const WEAPON_MANIFEST: &str = r#"{
    "schemaVersion": 1,
    "types": [
        {
            "fullName": "Game.Scripts.WeaponStatsData",
            "name": "WeaponStatsData",
            "typeId": 12237972924346918120,
            "fields": [
                { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                { "name": "level", "tomlKey": "level", "type": { "kind": "i32" } },
                { "name": "power", "tomlKey": "power", "type": { "kind": "i32" } }
            ]
        },
        {
            "fullName": "Game.Scripts.DialogData",
            "name": "DialogData",
            "typeId": 14433825520200229556,
            "fields": [
                { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                {
                    "name": "lines",
                    "tomlKey": "lines",
                    "type": { "kind": "array", "element": { "kind": "string" } }
                }
            ]
        }
    ]
}"#;

#[test]
fn builtin_engine_schema_resolves_deep_header_with_bare_fields() {
    let deep_header = "Acacia.Engine.Rendering3D.AcaciaShadowFeature";
    let bare = builtin_engine_data_schema("AcaciaShadowFeature").unwrap();
    let deep = builtin_engine_data_schema(deep_header).unwrap();

    assert_eq!(deep.fields, bare.fields);
    assert_eq!(deep.full_name, deep_header);
}

#[test]
fn builtin_engine_schema_resolves_bare_header_with_original_full_name() {
    let bare_header = "AcaciaShadowFeature";
    let schema = builtin_engine_data_schema(bare_header).unwrap();

    assert_eq!(schema.full_name, bare_header);
}

#[test]
fn builtin_engine_schema_rejects_non_engine_qualified_header_collision() {
    assert!(builtin_engine_data_schema("Game.Scripts.AcaciaShadowFeature").is_none());
}

#[test]
fn parses_scalar_schema_and_looks_up_by_short_and_full_name() {
    let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
    assert!(!manifest.is_empty());

    let weapon = manifest.lookup("WeaponStatsData").unwrap();
    assert_eq!(weapon.full_name, "Game.Scripts.WeaponStatsData");
    assert_eq!(weapon.type_id, 12237972924346918120);
    let keys: Vec<&str> = weapon.fields.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, vec!["kind", "level", "power"]);
    assert_eq!(weapon.fields[0].ty, FieldType::String);
    assert_eq!(weapon.fields[1].ty, FieldType::I32);

    // Looking up by the fully qualified name resolves the same schema.
    assert_eq!(
        manifest
            .lookup("Game.Scripts.WeaponStatsData")
            .unwrap()
            .name,
        "WeaponStatsData"
    );
}

#[test]
fn parses_array_field_type() {
    let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
    let dialog = manifest.lookup("DialogData").unwrap();
    let lines = dialog.fields.iter().find(|f| f.key == "lines").unwrap();
    assert_eq!(
        lines.ty,
        FieldType::Array {
            element: Box::new(FieldType::String)
        }
    );
}

#[test]
fn unknown_type_header_is_absent() {
    let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
    assert!(manifest.lookup("ArmorStatsData").is_none());
}

#[test]
fn type_names_lists_short_names_in_manifest_order() {
    let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
    assert_eq!(
        manifest.type_names(),
        vec!["WeaponStatsData".to_string(), "DialogData".to_string()]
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
    let err = DataAssetManifest::from_json(r#"{"schemaVersion": 99, "types": []}"#).unwrap_err();
    assert!(matches!(err, DataManifestError::UnsupportedVersion(99)));
}

#[test]
fn malformed_json_is_rejected() {
    let err = DataAssetManifest::from_json("not json").unwrap_err();
    assert!(matches!(err, DataManifestError::Parse(_)));
}

#[test]
fn fixed_v1_manifest_records_reject_unknown_fields() {
    for json in [
        r#"{"schemaVersion":1,"types":[],"unexpected":true}"#,
        r#"{"schemaVersion":1,"types":[{"fullName":"G.Data","name":"Data","typeId":1,"fields":[],"unexpected":true}]}"#,
        r#"{"schemaVersion":1,"types":[{"fullName":"G.Data","name":"Data","typeId":1,"fields":[{"name":"value","tomlKey":"value","type":{"kind":"i32"},"unexpected":true}]}]}"#,
    ] {
        assert!(matches!(
            DataAssetManifest::from_json(json),
            Err(DataManifestError::Parse(_))
        ));
    }
}

#[test]
fn parses_typed_and_bare_asset_ref_fields() {
    // An `AssetRef<T>` field is `{"kind":"assetRef", "asset_type": ...}`
    // (the serde key the Rust `FieldType` derive expects). A typed ref carries
    // `asset_type: {id, key}` where `key` is the target asset's catalog key;
    // a bare `AssetRef` carries `asset_type: null`.
    let json = r#"{
        "schemaVersion": 1,
        "types": [{
            "fullName": "G.EnemyData",
            "name": "EnemyData",
            "typeId": 1,
            "fields": [
                {
                    "name": "icon",
                    "tomlKey": "icon",
                    "type": {
                        "kind": "assetRef",
                        "asset_type": {
                            "id": "ca8a3842-6b76-5869-93c2-15a943395265",
                            "key": "Texture"
                        }
                    }
                },
                {
                    "name": "anything",
                    "tomlKey": "anything",
                    "type": { "kind": "assetRef", "asset_type": null }
                }
            ]
        }]
    }"#;
    let manifest = DataAssetManifest::from_json(json).unwrap();
    let fields = &manifest.lookup("EnemyData").unwrap().fields;

    // The typed ref keeps the catalog key for the picker's kind filter.
    match &fields[0].ty {
        FieldType::AssetRef {
            asset_type: Some(descriptor),
        } => assert_eq!(descriptor.key.as_str(), "Texture"),
        other => panic!("expected typed assetRef, got {other:?}"),
    }
    // The bare ref has no declared type, so the picker is unfiltered.
    assert_eq!(fields[1].ty, FieldType::AssetRef { asset_type: None });
}

#[test]
fn enum_field_carries_variants() {
    let json = r#"{
        "schemaVersion": 1,
        "types": [{
            "fullName": "G.LootData",
            "name": "LootData",
            "typeId": 1,
            "fields": [{
                "name": "rarity",
                "tomlKey": "rarity",
                "type": { "kind": "enum", "variants": ["Common", "Rare", "Epic"] }
            }]
        }]
    }"#;
    let manifest = DataAssetManifest::from_json(json).unwrap();
    let rarity = &manifest.lookup("LootData").unwrap().fields[0];
    assert_eq!(
        rarity.ty,
        FieldType::Enum {
            variants: vec!["Common".to_string(), "Rare".to_string(), "Epic".to_string()]
        }
    );
}
