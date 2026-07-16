#[test]
fn named_field_map_loader_requires_exact_manifest_entries_including_fieldless_behaviors() {
    let dir = std::env::temp_dir().join(format!(
        "acacia_named_field_map_{}_{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("test")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let current_id = xxhash_rust::xxh64::xxh64(b"Game.Current", 0);
    let legacy_id = xxhash_rust::xxh64::xxh64(b"Game.Legacy", 0);
    let fieldless_id = xxhash_rust::xxh64::xxh64(b"Game.Fieldless", 0);
    let mut current = aliased_field_map_entry();
    current.type_id = current_id;
    current.type_aliases.push(legacy_id);
    current.type_aliases.sort_unstable();
    let fieldless = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: fieldless_id,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: vec![],
        dynamic_fields: vec![],
        default_blob: vec![],
        dynamic_defaults: vec![],
    })
    .expect("seal canonical v8 field-map fixture");
    std::fs::write(
        dir.join("field_map.bin"),
        build_field_map_bin(&[current, fieldless]),
    )
    .unwrap();
    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","name":"Current","typeId":{current_id},"callbackMask":0,"dimension":"general"}},{{"fullName":"Game.Fieldless","name":"Fieldless","typeId":{fieldless_id},"callbackMask":0,"dimension":"general"}}]}}"#
        ),
    )
    .unwrap();

    let mut map = load_named_field_map(&dir).unwrap();
    assert_eq!(map.get_by_name("Game.Current").unwrap().type_id, current_id);
    assert_eq!(
        map.get_by_name("Game.Fieldless").unwrap().type_id,
        fieldless_id
    );
    assert_eq!(map.get_by_id(2).unwrap().type_id, current_id);
    assert!(map.get_by_name("Game.Legacy").is_none());
    assert_eq!(
        map.canonical_name_for_authored("Game.Current"),
        Some("Game.Current")
    );
    assert_eq!(
        map.canonical_name_for_authored("Game.Legacy"),
        Some("Game.Current")
    );
    assert_eq!(map.canonical_name_for_authored("Game.Unknown"), None);
    map.validate_canonical_registrations([
        ("Game.Current", current_id),
        ("Game.Fieldless", fieldless_id),
    ])
    .unwrap();
    assert!(map
        .validate_canonical_registrations([("Game.Current", 2), ("Game.Fieldless", fieldless_id),])
        .is_err());
    assert!(map
        .validate_canonical_registrations([("Game.Current", current_id)])
        .is_err());
    let current_layout = map.get_by_id(current_id).unwrap().layout_fingerprint;
    map.validate_canonical_registration("Game.Current", current_id, current_layout)
        .unwrap();
    assert!(map
        .validate_canonical_registration("Game.Current", 2, current_layout)
        .is_err());
    assert!(map
        .validate_canonical_registration("Game.Unknown", current_id, current_layout)
        .is_err());
    assert!(map
        .validate_canonical_registration("Game.Current", current_id, current_layout ^ 1)
        .is_err());
    map.register_name("Game.Current".to_string(), 2);
    map.register_name("Game.Injected".to_string(), current_id);
    assert_eq!(map.get_by_name("Game.Current").unwrap().type_id, current_id);
    assert!(map.get_by_name("Game.Injected").is_none());

    let field_map_bytes = std::fs::read(dir.join("field_map.bin")).unwrap();
    let manifest_bytes = std::fs::read(dir.join("behavior_manifest.json")).unwrap();
    let parsed = parse_named_field_map(&field_map_bytes, &manifest_bytes).unwrap();
    assert_eq!(
        parsed.get_by_name("Game.Current").unwrap().type_id,
        current_id
    );

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}},{{"fullName":"Game.AliasCollision","typeId":2}}]}}"#
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}}]}}"#
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}},{{"fullName":"Game.Stale","typeId":{}}}]}}"#,
            xxhash_rust::xxh64::xxh64(b"Game.Stale", 0)
        ),
    )
    .unwrap();
    assert!(load_named_field_map(&dir).is_err());

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{fieldless_id}}},{{"fullName":"Game.Fieldless","typeId":{current_id}}}]}}"#
        ),
    )
    .unwrap();
    let error = match load_named_field_map(&dir) {
        Ok(_) => panic!("swapped behavior IDs must be rejected"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("canonical xxHash64 ID"));

    std::fs::write(
        dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Current","typeId":{current_id}}},{{"fullName":"Game.Fieldless","typeId":{fieldless_id}}}]}}"#
        ),
    )
    .unwrap();
    let error = match load_named_field_map(&dir) {
        Ok(_) => panic!("duplicate behavior names and IDs must be rejected"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("repeats fullName"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn parse_single_entry() {
    let mut default_blob = Vec::new();
    default_blob.extend_from_slice(&12.5f32.to_le_bytes());
    default_blob.extend_from_slice(&42i32.to_le_bytes());
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xDEADBEEF,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
                aliases: vec![],
            },
            FieldEntry {
                replication: ReplicationPolicy::replicated(true),
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
                aliases: vec![],
            },
        ],
        dynamic_fields: Vec::new(),
        default_blob,
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v8 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types.len(), 1);
    assert_eq!(parsed.script_types[0], entry);
}

#[test]
fn parse_dynamic_fields() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1A,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![
            DynamicFieldEntry {
                replication: ReplicationPolicy::replicated(false),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "LabelEmpty".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "LabelNull".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "ScoresEmpty".to_owned(),
                aliases: vec![],
            },
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "ScoresNull".to_owned(),
                aliases: vec![],
            },
        ],
        default_blob: Vec::new(),
        dynamic_defaults: vec![
            DynamicFieldDefault {
                name: "LabelEmpty".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "LabelNull".to_owned(),
                bytes: (-1i32).to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "ScoresEmpty".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
            DynamicFieldDefault {
                name: "ScoresNull".to_owned(),
                bytes: (-1i32).to_le_bytes().to_vec(),
            },
        ],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = build_field_map_bin(std::slice::from_ref(&entry));
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn field_map_v8_parses_math_collection_declaration_defaults() {
    assert_eq!(VERSION, 8);
    let mut default = 1i32.to_le_bytes().to_vec();
    for component in [1.25f32, -2.5, 3.75] {
        default.extend_from_slice(&component.to_le_bytes());
    }
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x0A7A,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: 0,
            value_tag: 0,
            name: "Positions".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Positions".to_owned(),
            bytes: default,
        }],
    })
    .expect("seal canonical v8 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn field_map_rejects_malformed_math_collection_declaration_defaults() {
    let entry = crate::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x0A7B,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: 0,
            value_tag: 0,
            name: "Positions".to_owned(),
            aliases: vec![],
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Positions".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v8 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Positions":[[1.0,2.0]]}"#,
    );

    let error = parse_field_map(&data).unwrap_err();
    assert!(error
        .to_string()
        .contains("dynamic scalar tag 9 must be an array of exactly 3 numbers"));
}

#[test]
fn field_map_rejects_unsupported_dynamic_tags_before_null_or_empty_defaults() {
    const UNSUPPORTED_TAG: u8 = 23;
    let cases = [
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: UNSUPPORTED_TAG,
                name: "Scalar".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Array,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "Array".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::List,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "List".to_owned(),
                aliases: vec![],
            },
            serde_json::json!([]),
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: UNSUPPORTED_TAG,
                value_tag: DYNAMIC_TAG_I32,
                name: "DictionaryKey".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported dictionary key tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_I32,
                value_tag: UNSUPPORTED_TAG,
                name: "DictionaryValue".to_owned(),
                aliases: vec![],
            },
            serde_json::json!([]),
            "unsupported tag 23",
        ),
        (
            DynamicFieldEntry {
                replication: Default::default(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
                kind: DynamicFieldKind::Set,
                element_tag: UNSUPPORTED_TAG,
                key_tag: 0,
                value_tag: 0,
                name: "Set".to_owned(),
                aliases: vec![],
            },
            serde_json::Value::Null,
            "unsupported tag 23",
        ),
    ];

    for (field, default, expected) in cases {
        let error = parse_field_map(&build_single_dynamic_field_map(&field, default)).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "unexpected error for {}: {error}",
            field.name
        );
    }
}

#[test]
fn field_map_rejects_tags_in_roles_unused_by_the_dynamic_kind() {
    let cases = [
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Scalar".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Array,
            element_tag: DYNAMIC_TAG_VECTOR2,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "Array".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_VECTOR3,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "List".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: DYNAMIC_TAG_VECTOR2,
            value_tag: DYNAMIC_TAG_QUATERNION,
            name: "Dictionary".to_owned(),
            aliases: vec![],
        },
        DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_VECTOR4,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            name: "Set".to_owned(),
            aliases: vec![],
        },
    ];

    for field in cases {
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::Value::Null,
        ))
        .unwrap_err();
        assert!(
            error.to_string().contains("unused"),
            "unexpected error for {}: {error}",
            field.name
        );
    }
}

#[test]
fn field_map_rejects_reference_tags_as_dictionary_keys() {
    for key_tag in [FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF] {
        let field = DynamicFieldEntry {
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag,
            value_tag: DYNAMIC_TAG_QUATERNION,
            name: "References".to_owned(),
            aliases: vec![],
        };
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::Value::Null,
        ))
        .unwrap_err();
        assert!(error
            .to_string()
            .contains(&format!("unsupported dictionary key tag {key_tag}")));
    }
    let rid_key = DynamicFieldEntry {
        replication: Default::default(),
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: FIELD_TAG_REFERENCE_RID,
        value_tag: DYNAMIC_TAG_I32,
        name: "RidKeys".into(),
        aliases: vec![],
    };
    assert!(parse_field_map(&build_single_dynamic_field_map(
        &rid_key,
        serde_json::Value::Null,
    ))
    .unwrap_err()
    .to_string()
    .contains("dictionary key"));
}
