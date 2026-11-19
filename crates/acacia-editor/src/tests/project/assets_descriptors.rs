#[test]
fn parses_script_field_descriptors_keyed_by_full_name() {
    // A descriptor manifest as shipped metadata extraction writes it: one `script://`-keyed
    // entry per script, carrying typed fields with defaults; engine component
    // descriptors (non-`script://` keys) are ignored.
    let mover_id = DescriptorKey::new("script://GameAssembly/Game.Mover")
        .unwrap()
        .descriptor_id();
    let transform_id = DescriptorKey::new("acacia.core.Transform3D")
        .unwrap()
        .descriptor_id();
    let target_type_id = xxhash_rust::xxh64::xxh64(b"Game.EnemyTarget", 0);
    let json = r#"{
        "schemaVersion": $SCHEMA_V1,
        "components": [
            {
                "id": "$MOVER_ID",
                "key": "script://GameAssembly/Game.Mover",
                "name": "Mover",
                "displayName": "Mover",
                "category": "scripting",
                "dimension": "any",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": [
                    {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 3.5, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "mode", "displayName": "Mode", "ty": {"kind": "enum", "variants": ["Idle", "Run"]}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "target", "displayName": "Target", "ty": {"kind": "reference", "contract": {"declared_type": "Game.ITarget", "implementers": [{"full_name": "Game.EnemyTarget", "type_id": $TARGET_TYPE_ID}]}}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            },
            {
                "id": "$TRANSFORM_ID",
                "key": "acacia.core.Transform3D",
                "name": "Transform3D",
                "displayName": "Transform3D",
                "category": "core",
                "dimension": "any",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": []
            }
        ]
    }"#
    .replace(
        "$SCHEMA_V1",
        &acacia_api_manifest::DescriptorManifest::SCHEMA_V1.to_string(),
    )
    .replace("$MOVER_ID", &mover_id.to_string())
    .replace("$TRANSFORM_ID", &transform_id.to_string())
    .replace("$TARGET_TYPE_ID", &target_type_id.to_string());
    let by_name = parse_script_descriptors(&json);
    assert_eq!(by_name.len(), 1, "only the script:// entry is harvested");
    let fields = &by_name.get("Game.Mover").expect("Game.Mover descriptor").fields;
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].ty, FieldType::F32);
    assert_eq!(fields[0].default_value, Some(DescriptorValue::new(3.5_f64)));
    assert_eq!(
        fields[1].ty,
        FieldType::Enum {
            variants: vec!["Idle".to_string(), "Run".to_string()],
            values: Vec::new(),
        }
    );
    let FieldType::Reference { contract } = &fields[2].ty else {
        panic!("target must parse as a reference field");
    };
    assert_eq!(contract.declared_type, "Game.ITarget");
    assert_eq!(contract.implementers[0].full_name, "Game.EnemyTarget");
    assert_eq!(contract.implementers[0].type_id, target_type_id);
}
