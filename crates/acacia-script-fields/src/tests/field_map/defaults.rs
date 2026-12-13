#[test]
fn parse_seeds_native_dictionary_defaults() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C7,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v1 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_accepts_ordered_pair_defaults_for_string_key_dictionaries() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C8,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Lookup":[["beta",2],["alpha",1]]}"#,
    );

    let parsed = parse_field_map(&data).unwrap();
    let mut expected = 2i32.to_le_bytes().to_vec();
    expected.extend_from_slice(&4i32.to_le_bytes());
    expected.extend_from_slice(b"beta");
    expected.extend_from_slice(&2i32.to_le_bytes());
    expected.extend_from_slice(&5i32.to_le_bytes());
    expected.extend_from_slice(b"alpha");
    expected.extend_from_slice(&1i32.to_le_bytes());
    assert_eq!(parsed.script_types[0].dynamic_defaults[0].bytes, expected);
}

#[test]
fn parse_rejects_json_object_dictionary_declaration_defaults() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C9,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_I32,
            name: "Lookup".to_owned(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Lookup".to_owned(),
            bytes: (-1i32).to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Lookup":{"beta":2,"alpha":1}}"#,
    );

    let error = parse_field_map(&data).unwrap_err();
    assert!(error
        .to_string()
        .contains("declaration default for Lookup must be an array or null"));
}

#[test]
fn field_map_v1_parses_set_kind_and_declaration_default() {
    let mut default = 1i32.to_le_bytes().to_vec();
    default.extend_from_slice(&7i32.to_le_bytes());
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x5E7,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Set,
            element_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            name: "Values".to_owned(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes: default,
        }],
    })
    .expect("seal canonical v1 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_does_not_seed_unwoven_dynamic_scalar_defaults() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xD1C8,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_CHAR,
            name: "Letter".to_owned(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v1 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry]);
}

#[test]
fn parse_rejects_malformed_fixed_declaration_default() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD1,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v1 field-map fixture");
    let data =
        replace_single_entry_defaults(build_field_map_bin(&[entry]), r#"{"Speed":"not-a-number"}"#);
    let error = parse_field_map(&data).unwrap_err();
    assert!(error.to_string().contains("fixed field Speed"));
}

#[test]
fn parse_accepts_csharp_round_trip_text_for_f32_max() {
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF32A,
        layout_fingerprint: 0,
        blob_size: 12,
        blob_alignment: 4,
        fields: vec![
            FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Scalar".to_owned(),
            },
            FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 8,
                ecs_offset: 4,
                name: "Vector".to_owned(),
            },
        ],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 12],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v1 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Scalar":3.4028235e38,"Vector":[3.4028235e38,-3.4028235e38]}"#,
    );
    let parsed = parse_field_map(&data).unwrap();
    let blob = &parsed.script_types[0].default_blob;
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), f32::MAX);
    assert_eq!(f32::from_le_bytes(blob[4..8].try_into().unwrap()), f32::MAX);
    assert_eq!(
        f32::from_le_bytes(blob[8..12].try_into().unwrap()),
        -f32::MAX
    );
}

#[test]
fn parse_accepts_csharp_round_trip_text_for_dynamic_f32_max() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: super::DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF32B,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes: 0i32.to_le_bytes().to_vec(),
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Values":[3.4028235e38]}"#,
    );
    let parsed = parse_field_map(&data).unwrap();
    let bytes = &parsed.script_types[0].dynamic_defaults[0].bytes;
    assert_eq!(i32::from_le_bytes(bytes[0..4].try_into().unwrap()), 1);
    assert_eq!(
        f32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        f32::MAX
    );
}

#[test]
fn parse_rejects_out_of_range_dynamic_float_default() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Array,
        element_tag: super::DYNAMIC_TAG_F32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let mut bytes = 1i32.to_le_bytes().to_vec();
    bytes.extend_from_slice(&1.0f32.to_le_bytes());
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD2,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Values".to_owned(),
            bytes,
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let data =
        replace_single_entry_defaults(build_field_map_bin(&[entry]), r#"{"Values":[1e300]}"#);
    assert!(parse_field_map(&data).is_err());
}

#[test]
fn parse_rejects_invalid_dynamic_reference_default() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Targets".to_owned(),
    };
    let mut bytes = 1i32.to_le_bytes().to_vec();
    bytes.extend_from_slice(&[0; 16]);
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD3,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![field],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Targets".to_owned(),
            bytes,
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let data = replace_single_entry_defaults(
        build_field_map_bin(&[entry]),
        r#"{"Targets":["not-a-uuid"]}"#,
    );
    assert!(parse_field_map(&data).is_err());
}

#[test]
fn parse_accepts_empty_uuid_string_in_dynamic_reference_collection_default() {
    let empty_target = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: FIELD_TAG_NODE_REF,
        key_tag: 0,
        value_tag: 0,
        name: "Targets".to_owned(),
    };
    let empty_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xBAD4,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![empty_target],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: "Targets".to_owned(),
            bytes: {
                let mut payload = 1i32.to_le_bytes().to_vec();
                payload.extend_from_slice(&[0; 16]);
                payload
            },
        }],
    })
    .expect("seal canonical v1 field-map fixture");
    let empty_uuid_data =
        replace_single_entry_defaults(build_field_map_bin(std::slice::from_ref(&empty_entry)), r#"{"Targets":[""]}"#);
    let parsed = parse_field_map(&empty_uuid_data).unwrap();
    assert_eq!(parsed.script_types, vec![empty_entry]);
}

#[test]
fn parse_multiple_entries() {
    let entries = vec![
        crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 1,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Value".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v1 field-map fixture"),
        crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 2,
            layout_fingerprint: 0,
            blob_size: 16,
            blob_alignment: 8,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 3,
                ecs_offset: 0,
                name: "Position".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 16],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v1 field-map fixture"),
    ];
    let data = build_field_map_bin(&entries);
    let parsed = parse_field_map(&data).unwrap();
    assert_eq!(parsed.script_types, entries);
}

#[test]
fn bad_magic_returns_error() {
    let data = b"XXXX\x01\x00\x00\x00";
    let result = parse_field_map(data);
    assert!(result.is_err());
}

#[test]
fn field_map_v1_rejects_truncated_layouts_and_trailing_bytes() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let mut truncated = build_single_dynamic_field_map(&field, serde_json::json!([]));
    let layout_start = truncated
        .windows(field.name.len())
        .position(|window| window == field.name.as_bytes())
        .expect("dynamic field name")
        + field.name.len()
        + 2;
    truncated.truncate(layout_start);
    truncated.extend_from_slice(&1u16.to_le_bytes());
    truncated.push(DYNAMIC_TAG_I32);
    truncated.extend_from_slice(&u16::MAX.to_le_bytes());
    truncated.extend_from_slice(&5u16.to_le_bytes());
    truncated.extend_from_slice(b"ab");
    let error = parse_field_map(&truncated).unwrap_err();
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::UnexpectedEof,
        "unexpected error: {error}"
    );

    let mut trailing = build_field_map_bin(&[]);
    trailing.push(0);
    assert!(parse_field_map(&trailing)
        .unwrap_err()
        .to_string()
        .contains("trailing bytes"));
}

#[test]
fn load_missing_file_returns_empty() {
    let path = Path::new("/tmp/nonexistent_field_map.bin");
    let entries = load_field_map(path).unwrap();
    assert!(entries.script_types.is_empty());
}
