use super::*;

fn document(kind: &str) -> ScriptManifestJson {
    ScriptManifestJson {
        schema: acacia_script_manifest::SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: 1,
        scripts: Vec::new(),
        data: vec![DataJson {
            name: "project::Palette".into(),
            type_id: 17,
            catalog_id: "project.palette".into(),
            size: 8,
            align: 8,
            fields: vec![FieldJson {
                name: "textures".into(),
                kind: kind.into(),
                list: true,
                asset_type: Some("acacia.image.texture".into()),
                default: Some(serde_json::json!(["texture-id"])),
            }],
        }],
    }
}

#[test]
fn published_data_keeps_asset_types_lists_and_defaults() {
    let output = tempfile::tempdir().unwrap();
    write_documents(&[document("asset_ref")], output.path()).unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.path().join(DATA_FILE_NAME)).unwrap())
            .unwrap();
    let field = &json["types"][0]["fields"][0];
    assert_eq!(json["types"][0]["name"], "Palette");
    assert_eq!(field["ty"]["kind"], "array");
    assert_eq!(field["ty"]["element"]["kind"], "assetRef");
    assert_eq!(
        field["ty"]["element"]["asset_type"]["key"],
        "acacia.image.texture"
    );
    assert_eq!(field["defaultValue"], serde_json::json!(["texture-id"]));
}

#[test]
fn invalid_data_keeps_both_previous_manifests() {
    let output = tempfile::tempdir().unwrap();
    for file in [FILE_NAME, DATA_FILE_NAME] {
        std::fs::write(output.path().join(file), "previous metadata").unwrap();
    }
    let error = write_documents(&[document("unknown")], output.path()).unwrap_err();
    assert!(error.contains("project::Palette.textures"));
    for file in [FILE_NAME, DATA_FILE_NAME] {
        assert_eq!(
            std::fs::read_to_string(output.path().join(file)).unwrap(),
            "previous metadata"
        );
    }
}

#[test]
fn native_script_entry_carries_its_classification() {
    let script = ScriptJson {
        name: "project::Mover".into(),
        type_id: 31,
        callback_mask: 1,
        execution_order: 0,
        size: 4,
        align: 4,
        component_reads: Vec::new(),
        component_writes: Vec::new(),
        resource_reads: Vec::new(),
        resource_writes: Vec::new(),
        event_reads: Vec::new(),
        fields: vec![FieldJson {
            name: "speed".into(),
            kind: "f32".into(),
            list: false,
            asset_type: None,
            default: Some(serde_json::json!(2.0)),
        }],
        layout_claims: Vec::new(),
    };
    let output = tempfile::tempdir().unwrap();
    write_behavior(&[script], output.path()).unwrap();
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output.path().join(FILE_NAME)).unwrap()).unwrap();

    let descriptor = &json["behaviors"][0]["descriptor"];
    assert_eq!(
        descriptor["classification"],
        serde_json::json!({
            "authoring": true,
            "runtimeOnly": false,
            "hidden": false,
            "serializable": true,
            "scriptVisible": true,
        })
    );
    assert_eq!(descriptor["key"], "script://Rust/project::Mover");
    assert_eq!(descriptor["displayName"], "Mover");
    assert_eq!(descriptor["category"], "scripting");
    assert_eq!(descriptor["dimension"], "any");
    assert_eq!(descriptor["fields"][0]["name"], "speed");
    let parsed: acacia_api_desc::ComponentDescriptor =
        serde_json::from_value(descriptor.clone()).unwrap();
    parsed.validate().unwrap();
}
