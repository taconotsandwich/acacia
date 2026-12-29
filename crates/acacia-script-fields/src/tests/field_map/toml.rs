#[test]
fn blob_to_value_table_basic_types() {
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
        },
    ];
    let mut blob = vec![0u8; 8];
    blob[0..4].copy_from_slice(&5.0f32.to_le_bytes());
    blob[4..8].copy_from_slice(&100i32.to_le_bytes());

    let table = blob_to_value_table(&blob, &fields);
    assert_eq!(table.get("Speed").unwrap().as_float().unwrap(), 5.0);
    assert_eq!(table.get("Health").unwrap().as_integer().unwrap(), 100);
}

#[test]
fn blob_to_value_table_bool_field() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: 2,
        ecs_offset: 0,
        name: "Active".to_owned(),
    }];
    let blob = vec![1u8];
    let table = blob_to_value_table(&blob, &fields);
    assert!(table.get("Active").unwrap().as_bool().unwrap());
}

#[test]
fn blob_to_value_table_vec3_field() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: 9,
        ecs_offset: 0,
        name: "Position".to_owned(),
    }];
    let mut blob = vec![0u8; 12];
    blob[0..4].copy_from_slice(&1.0f32.to_le_bytes());
    blob[4..8].copy_from_slice(&2.0f32.to_le_bytes());
    blob[8..12].copy_from_slice(&3.0f32.to_le_bytes());

    let table = blob_to_value_table(&blob, &fields);
    let arr = table.get("Position").unwrap().as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert_eq!(arr[0].as_float().unwrap(), 1.0);
    assert_eq!(arr[1].as_float().unwrap(), 2.0);
    assert_eq!(arr[2].as_float().unwrap(), 3.0);
}

#[test]
fn value_table_to_blob_basic_types() {
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
        },
    ];
    let mut table = acacia_binary::Table::new();
    table.insert("Speed".to_owned(), acacia_binary::Value::Float(5.0));
    table.insert("Health".to_owned(), acacia_binary::Value::Integer(100));

    let blob = value_table_to_blob(&table, &fields, 8);
    let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
    let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
    assert_eq!(speed, 5.0);
    assert_eq!(health, 100);
}

#[test]
fn value_table_to_blob_missing_key_stays_zero() {
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
        },
    ];
    let mut table = acacia_binary::Table::new();
    table.insert("Speed".to_owned(), acacia_binary::Value::Float(3.0));

    let blob = value_table_to_blob(&table, &fields, 8);
    let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
    let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
    assert_eq!(speed, 3.0);
    assert_eq!(health, 0);
}

#[test]
fn asset_ref_blob_toml_round_trip() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_ASSET_REF,
        ecs_offset: 0,
        name: "Prefab".to_owned(),
    }];
    let asset_id = uuid::Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").unwrap();
    let mut original = vec![0u8; 16];
    original.copy_from_slice(asset_id.as_bytes());

    let table = blob_to_value_table(&original, &fields);
    assert_eq!(
        table.get("Prefab").and_then(acacia_binary::Value::as_str),
        Some("6f9619ff-8b86-d011-b42d-00cf4fc964ff")
    );

    let restored = value_table_to_blob(&table, &fields, 16);
    assert_eq!(restored, original);
}

#[test]
fn empty_asset_ref_blob_serializes_as_empty_string() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_ASSET_REF,
        ecs_offset: 0,
        name: "Prefab".to_owned(),
    }];

    let table = blob_to_value_table(&[0u8; 16], &fields);
    assert_eq!(table.get("Prefab").and_then(acacia_binary::Value::as_str), Some(""));

    let restored = value_table_to_blob(&table, &fields, 16);
    assert_eq!(restored, vec![0u8; 16]);
}

#[test]
fn node_ref_blob_toml_round_trip() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_NODE_REF,
        ecs_offset: 0,
        name: "TargetNode".to_owned(),
    }];
    let node_id = uuid::Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").unwrap();
    let mut original = vec![0u8; 16];
    original.copy_from_slice(node_id.as_bytes());

    let table = blob_to_value_table(&original, &fields);
    assert_eq!(
        table.get("TargetNode").and_then(acacia_binary::Value::as_str),
        Some("6f9619ff-8b86-d011-b42d-00cf4fc964ff")
    );

    let restored = value_table_to_blob(&table, &fields, 16);
    assert_eq!(restored, original);
}

#[test]
fn empty_node_ref_blob_serializes_as_empty_string() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: FIELD_TAG_NODE_REF,
        ecs_offset: 0,
        name: "TargetNode".to_owned(),
    }];

    let table = blob_to_value_table(&[0u8; 16], &fields);
    assert_eq!(table.get("TargetNode").and_then(acacia_binary::Value::as_str), Some(""));

    let restored = value_table_to_blob(&table, &fields, 16);
    assert_eq!(restored, vec![0u8; 16]);
}

#[test]
fn blob_toml_round_trip() {
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 0,
            ecs_offset: 0,
            name: "Speed".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 1,
            ecs_offset: 4,
            name: "Health".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 2,
            ecs_offset: 8,
            name: "Active".to_owned(),
        },
    ];
    let mut original = vec![0u8; 12];
    original[0..4].copy_from_slice(&7.5f32.to_le_bytes());
    original[4..8].copy_from_slice(&42i32.to_le_bytes());
    original[8] = 1;

    let table = blob_to_value_table(&original, &fields);
    let restored = value_table_to_blob(&table, &fields, 12);

    assert_eq!(original[0..9], restored[0..9]);
}

#[test]
fn extended_fixed_integer_tags_round_trip_through_defaults_and_toml() {
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I8,
            ecs_offset: 0,
            name: "Bias".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_U16,
            ecs_offset: 2,
            name: "Capacity".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_CHAR,
            ecs_offset: 4,
            name: "Marker".to_owned(),
        },
    ];
    let mut default_blob = vec![0u8; 6];
    default_blob[0] = (-7i8).to_le_bytes()[0];
    default_blob[2..4].copy_from_slice(&65000u16.to_le_bytes());
    default_blob[4..6].copy_from_slice(&937u16.to_le_bytes());
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xE17E,
        layout_fingerprint: 0,
        blob_size: 6,
        blob_alignment: 2,
        fields,
        dynamic_fields: Vec::new(),
        default_blob,
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v1 field-map fixture");

    let parsed = parse_field_map(&build_field_map_bin(std::slice::from_ref(&entry))).unwrap();
    assert_eq!(parsed.script_types, vec![entry.clone()]);

    let table = blob_to_value_table(&entry.default_blob, &entry.fields);
    assert_eq!(table["Bias"].as_integer(), Some(-7));
    assert_eq!(table["Capacity"].as_integer(), Some(65000));
    assert_eq!(table["Marker"].as_integer(), Some(937));
    assert_eq!(
        value_table_to_blob(&table, &entry.fields, entry.blob_size as usize),
        entry.default_blob
    );
    let mut strict_blob = vec![0u8; entry.blob_size as usize];
    try_apply_value_table_to_blob(&table, &entry.fields, &mut strict_blob).unwrap();
    assert_eq!(strict_blob, entry.default_blob);

    let mut invalid = table;
    invalid.insert("Bias".to_owned(), acacia_binary::Value::Integer(128));
    let error =
        try_apply_value_table_to_blob(&invalid, &entry.fields, &mut vec![0u8; entry.blob_size as usize]).unwrap_err();
    assert!(
        matches!(
            &error,
            crate::FixedBlobApplyError::InvalidValue { field, expected }
                if field == "Bias" && *expected == "must be an i8"
        ),
        "{error}"
    );
}

#[test]
fn only_live_values_may_be_infinite_and_out_of_range_falls_back() {
    use acacia_binary::Value;

    let fields: Vec<_> = [("Single", 0, 0), ("Double", 3, 8), ("Pair", 8, 16)]
        .into_iter()
        .map(|(name, type_tag, ecs_offset)| FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag,
            ecs_offset,
            name: name.to_owned(),
        })
        .collect();
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x7777,
        layout_fingerprint: 0,
        blob_size: 24,
        blob_alignment: 8,
        fields: fields.clone(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 24],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let field_map = FieldMapResource::from_entries(vec![entry.clone()]);
    let old_types = field_map.live_field_types_for_script(entry.type_id).unwrap();
    let infinite = f64::INFINITY;
    for (name, value) in [
        ("Single", Value::Float(infinite)),
        ("Double", Value::Float(infinite)),
        ("Pair", Value::Array(vec![Value::Float(1.0), Value::Float(infinite)])),
    ] {
        let table = acacia_binary::Table::from([(name.to_owned(), value.clone())]);
        let mut blob = vec![0; 24];

        try_apply_value_table_to_blob(&table, &fields, &mut blob).expect_err("no scene holds an infinite value");
        let fallbacks =
            apply_live_value_table_to_blob(&table, &entry, &field_map, &old_types, None, &mut blob).unwrap();
        assert!(fallbacks.is_empty(), "{fallbacks:?}");

        assert_eq!(blob_to_value_table(&blob, &fields)[name], value);
    }

    for (name, value, old_tag, expected_from, expected_to) in [
        ("Single", Value::Float(1e300), DYNAMIC_TAG_F64, "double", "float"),
        (
            "Pair",
            Value::Array(vec![Value::Float(1.0), Value::Float(1e300)]),
            DYNAMIC_TAG_VECTOR2,
            "Vector2",
            "Vector2",
        ),
        ("Double", Value::String("fast".to_owned()), DYNAMIC_TAG_STRING, "string", "double"),
    ] {
        let table = acacia_binary::Table::from([(name.to_owned(), value)]);
        try_apply_value_table_to_blob(&table, &fields, &mut [0; 24]).expect_err("authored records stay strict");
        let mut live_old = old_types.clone();
        live_old.insert(name.to_owned(), LiveFieldType::scalar(old_tag));
        let mut blob = vec![0x5a; 24];
        let fallbacks =
            apply_live_value_table_to_blob(&table, &entry, &field_map, &live_old, None, &mut blob).unwrap();
        assert_eq!(blob, vec![0x5a; 24], "initializer bytes stay untouched on fallback");
        assert_eq!(
            fallbacks,
            vec![LiveFieldFallback {
                field: name.to_owned(),
                from_type: expected_from.to_owned(),
                to_type: expected_to.to_owned(),
            }]
        );
    }
}

#[test]
fn u64_values_above_i64_max_round_trip_as_toml_strings() {
    let fields = vec![FieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        type_tag: 7,
        ecs_offset: 0,
        name: "Mask".to_owned(),
    }];
    let original_value = i64::MAX as u64 + 42;
    let mut original = vec![0u8; 8];
    original.copy_from_slice(&original_value.to_le_bytes());

    let table = blob_to_value_table(&original, &fields);
    let expected = original_value.to_string();
    assert_eq!(
        table.get("Mask").and_then(acacia_binary::Value::as_str),
        Some(expected.as_str())
    );

    let restored = value_table_to_blob(&table, &fields, 8);
    assert_eq!(u64::from_le_bytes(restored[0..8].try_into().unwrap()), original_value);
}

#[test]
fn dynamic_binary_toml_round_trip() {
    let field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_STRING,
        key_tag: 0,
        value_tag: 0,
        name: "Tags".to_owned(),
    };
    let value = acacia_binary::Value::Array(vec![
        acacia_binary::Value::String("alpha".to_owned()),
        acacia_binary::Value::String("beta".to_owned()),
    ]);

    let bytes = dynamic_value_to_binary(&value, &field).unwrap();
    let restored = dynamic_binary_to_value(&bytes, &field).unwrap();

    assert_eq!(restored, value);
}

#[test]
fn dynamic_math_collections_round_trip_exact_nested_vectors() {
    fn vector(components: &[f32]) -> acacia_binary::Value {
        acacia_binary::Value::Array(components.iter().copied().map(acacia_binary::f32_to_value).collect())
    }

    for (tag, value, width) in [
        (DYNAMIC_TAG_VECTOR2, vector(&[1.25, -2.5]), 8),
        (DYNAMIC_TAG_VECTOR3, vector(&[1.0, 2.0, 3.0]), 12),
        (DYNAMIC_TAG_VECTOR4, vector(&[1.0, 2.0, 3.0, 4.0]), 16),
        (DYNAMIC_TAG_QUATERNION, vector(&[0.1, 0.2, 0.3, 0.9]), 16),
    ] {
        let field = DynamicFieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
            kind: DynamicFieldKind::List,
            element_tag: tag,
            key_tag: 0,
            value_tag: 0,
            name: "Values".to_owned(),
        };
        let authored = acacia_binary::Value::Array(vec![value]);
        let bytes = dynamic_value_to_binary(&authored, &field).unwrap();
        assert_eq!(bytes.len(), 4 + width);
        assert_eq!(dynamic_binary_to_value(&bytes, &field), Some(authored));
    }
}

#[test]
fn dynamic_math_values_require_exact_component_counts_and_payload_widths() {
    let field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_VECTOR3,
        key_tag: 0,
        value_tag: 0,
        name: "Positions".to_owned(),
    };
    let too_short = acacia_binary::Value::Array(vec![acacia_binary::Value::Array(vec![
        acacia_binary::Value::Float(1.0),
        acacia_binary::Value::Float(2.0),
    ])]);
    assert_eq!(dynamic_value_to_binary(&too_short, &field), None);

    let mut truncated = 1i32.to_le_bytes().to_vec();
    truncated.extend_from_slice(&[0; 8]);
    assert_eq!(dynamic_binary_to_value(&truncated, &field), None);
}

#[test]
fn vector_dictionary_and_set_normalization_match_managed_equality() {
    let vector = |x: f64, y: f64| {
        acacia_binary::Value::Array(vec![acacia_binary::Value::Float(x), acacia_binary::Value::Float(y)])
    };
    let dictionary = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_VECTOR2,
        value_tag: DYNAMIC_TAG_I32,
        name: "Lookup".to_owned(),
    };
    let rows = acacia_binary::Value::Array(vec![
        dictionary_row(vector(0.0, 2.0), acacia_binary::Value::Integer(10)),
        dictionary_row(vector(-0.0, 2.0), acacia_binary::Value::Integer(20)),
    ]);
    let bytes = dynamic_value_to_binary(&rows, &dictionary).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 1);
    let decoded = dynamic_binary_to_value(&bytes, &dictionary).unwrap();
    let decoded = decoded.as_array().unwrap();
    assert_eq!(decoded.len(), 1);
    assert_eq!(
        decoded[0]
            .as_table()
            .and_then(|row| row.get("Value"))
            .and_then(acacia_binary::Value::as_integer),
        Some(20)
    );

    let set = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_QUATERNION,
        key_tag: 0,
        value_tag: 0,
        name: "Rotations".to_owned(),
    };
    let rotations = acacia_binary::Value::Array(vec![
        acacia_binary::Value::Array(
            [0.1, 0.2, 0.3, 0.9]
                .into_iter()
                .map(acacia_binary::Value::Float)
                .collect(),
        ),
        acacia_binary::Value::Array(
            [-0.1, -0.2, -0.3, -0.9]
                .into_iter()
                .map(acacia_binary::Value::Float)
                .collect(),
        ),
    ]);
    let bytes = dynamic_value_to_binary(&rotations, &set).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
}

#[test]
fn dynamic_f64_scalar_and_fixed_blob_f64_vectors_and_rid_round_trip() {
    let f64_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_F64,
        name: "Precise".to_owned(),
    };
    let encoded = dynamic_value_to_binary(&acacia_binary::Value::Float(-0.0), &f64_field).unwrap();
    assert_eq!(encoded, 0.0f64.to_le_bytes());
    let encoded = dynamic_value_to_binary(&acacia_binary::Value::Float(12.25), &f64_field).unwrap();
    assert_eq!(encoded, 12.25f64.to_le_bytes());
    assert_eq!(
        dynamic_binary_to_value(&encoded, &f64_field),
        Some(acacia_binary::Value::Float(12.25))
    );

    let fixed_fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 3,
            ecs_offset: 0,
            name: "Precise".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 8,
            ecs_offset: 8,
            name: "Vec2".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 9,
            ecs_offset: 16,
            name: "Vec3".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 10,
            ecs_offset: 28,
            name: "Vec4".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 11,
            ecs_offset: 44,
            name: "Quat".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 64,
            name: "Ability".to_owned(),
        },
    ];
    let floats =
        |vals: &[f64]| acacia_binary::Value::Array(vals.iter().copied().map(acacia_binary::Value::Float).collect());
    let mut table = acacia_binary::Table::new();
    table.insert("Precise".to_owned(), acacia_binary::Value::Float(9.5));
    table.insert("Vec2".to_owned(), floats(&[1.0, 2.0]));
    table.insert("Vec3".to_owned(), floats(&[3.0, 4.0, 5.0]));
    table.insert("Vec4".to_owned(), floats(&[6.0, 7.0, 8.0, 9.0]));
    table.insert("Quat".to_owned(), floats(&[0.25, 0.5, 0.75, 1.0]));
    table.insert(
        "Ability".to_owned(),
        acacia_binary::Value::Integer(MAX_REFERENCE_RID as i64),
    );

    let blob = value_table_to_blob(&table, &fixed_fields, 72);
    assert_eq!(f64::from_le_bytes(blob[0..8].try_into().unwrap()), 9.5);
    assert_eq!(f32::from_le_bytes(blob[8..12].try_into().unwrap()), 1.0);
    assert_eq!(f32::from_le_bytes(blob[12..16].try_into().unwrap()), 2.0);
    assert_eq!(f32::from_le_bytes(blob[16..20].try_into().unwrap()), 3.0);
    assert_eq!(f32::from_le_bytes(blob[20..24].try_into().unwrap()), 4.0);
    assert_eq!(f32::from_le_bytes(blob[24..28].try_into().unwrap()), 5.0);
    assert_eq!(f32::from_le_bytes(blob[28..32].try_into().unwrap()), 6.0);
    assert_eq!(f32::from_le_bytes(blob[40..44].try_into().unwrap()), 9.0);
    assert_eq!(f32::from_le_bytes(blob[44..48].try_into().unwrap()), 0.25);
    assert_eq!(f32::from_le_bytes(blob[56..60].try_into().unwrap()), 1.0);
    assert_eq!(u64::from_le_bytes(blob[64..72].try_into().unwrap()), MAX_REFERENCE_RID);

    let mut strict_blob = vec![0u8; 72];
    try_apply_value_table_to_blob(&table, &fixed_fields, &mut strict_blob).unwrap();
    assert_eq!(strict_blob, blob);

    let mut negative_rid = acacia_binary::Table::new();
    negative_rid.insert("Ability".to_owned(), acacia_binary::Value::Integer(-1));
    assert!(try_apply_value_table_to_blob(&negative_rid, &fixed_fields, &mut strict_blob).is_err());
}
