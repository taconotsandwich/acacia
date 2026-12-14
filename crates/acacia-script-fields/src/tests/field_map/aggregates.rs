fn aggregate_layout() -> Vec<AggregateLeaf> {
    vec![
        AggregateLeaf {
            path: "Number".to_owned(),
            tag: DYNAMIC_TAG_I32,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Nested.Weight".to_owned(),
            tag: DYNAMIC_TAG_F32,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Nested.Target".to_owned(),
            tag: FIELD_TAG_NODE_REF,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Label".to_owned(),
            tag: DYNAMIC_TAG_STRING,
            former_names: Vec::new(),
        },
    ]
}

fn aggregate_value(number: i64, weight: f64, target: &str, label: &str) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        ("Number".to_owned(), acacia_binary::Value::Integer(number)),
        ("Nested.Weight".to_owned(), acacia_binary::Value::Float(weight)),
        (
            "Nested.Target".to_owned(),
            acacia_binary::Value::String(target.to_owned()),
        ),
        ("Label".to_owned(), acacia_binary::Value::String(label.to_owned())),
    ]))
}

#[test]
fn field_map_v1_round_trips_aggregate_role_layouts_and_defaults() {
    let target = "12345678-1234-5678-9abc-def012345678";
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: vec![AggregateLeaf {
            path: "Code".to_owned(),
            tag: DYNAMIC_TAG_I32,
            former_names: Vec::new(),
        }],
        value_layout: aggregate_layout(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
    };
    let defaults = serde_json::json!([[
        {"Code": 7},
        {
            "Number": 9,
            "Nested.Weight": -0.0,
            "Nested.Target": target,
            "Label": "ready"
        }
    ]]);

    let parsed = parse_field_map(&build_single_dynamic_field_map(&field, defaults)).unwrap();
    assert_eq!(parsed.script_types[0].dynamic_fields, vec![field.clone()]);
    let encoded = &parsed.script_types[0].dynamic_defaults[0].bytes;
    let restored = dynamic_binary_to_value(encoded, &field).unwrap();
    let value = restored.as_array().unwrap()[0]
        .as_table()
        .unwrap()
        .get("Value")
        .unwrap()
        .as_table()
        .unwrap();
    assert_eq!(
        value.get("Number").and_then(acacia_binary::Value::as_integer),
        Some(9)
    );
    assert_eq!(
        value.get("Nested.Target").and_then(acacia_binary::Value::as_str),
        Some(target)
    );

    let weight_offset = 4 + 8 + 4 + 4;
    assert_eq!(
        u32::from_le_bytes(
            encoded[weight_offset..weight_offset + 4]
                .try_into()
                .unwrap()
        ),
        0,
        "aggregate JSON defaults canonicalize negative zero"
    );
}

#[test]
fn field_map_v1_rejects_malformed_aggregate_layout_contracts() {
    let leaf = AggregateLeaf {
        path: "Value".to_owned(),
        tag: DYNAMIC_TAG_I32,
        former_names: Vec::new(),
    };
    let cases = [
        (
            DYNAMIC_TAG_AGGREGATE,
            Vec::new(),
            "requires a nonempty layout",
        ),
        (
            DYNAMIC_TAG_I32,
            vec![leaf.clone()],
            "requires an empty layout",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![AggregateLeaf {
                path: "".to_owned(),
                tag: DYNAMIC_TAG_I32,
                former_names: Vec::new(),
            }],
            "invalid canonical path",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![leaf.clone(), leaf.clone()],
            "claimed more than once",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![AggregateLeaf {
                path: "Nested".to_owned(),
                tag: DYNAMIC_TAG_AGGREGATE,
                former_names: Vec::new(),
            }],
            "unsupported scalar tag 19",
        ),
        (
            DYNAMIC_TAG_AGGREGATE,
            vec![
                AggregateLeaf {
                    path: "Nested".to_owned(),
                    tag: DYNAMIC_TAG_I32,
                    former_names: Vec::new(),
                },
                AggregateLeaf {
                    path: "Nested.Value".to_owned(),
                    tag: DYNAMIC_TAG_F32,
                    former_names: Vec::new(),
                },
            ],
            "prefix collision",
        ),
    ];

    for (tag, value_layout, expected) in cases {
        let field = DynamicFieldEntry { former_names: Vec::new(),
            replication: Default::default(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout,
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: tag,
            name: "Aggregate".to_owned(),
        };
        let error = parse_field_map(&build_single_dynamic_field_map(
            &field,
            serde_json::json!({}),
        ))
        .unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "unexpected error: {error}"
        );
    }
}

#[test]
fn aggregate_toml_accepts_nested_tables_and_emits_canonical_dotted_tables() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: aggregate_layout(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let target = "12345678-1234-5678-9abc-def012345678";
    let nested = acacia_binary::Value::Table(acacia_binary::Table::from_iter([
        ("Number".to_owned(), acacia_binary::Value::Integer(5)),
        (
            "Nested".to_owned(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                ("Weight".to_owned(), acacia_binary::Value::Float(2.5)),
                ("Target".to_owned(), acacia_binary::Value::String(target.to_owned())),
            ])),
        ),
        ("Label".to_owned(), acacia_binary::Value::String("ok".to_owned())),
    ]));
    let authored = acacia_binary::Value::Array(vec![nested]);
    let bytes = dynamic_value_to_binary(&authored, &field).unwrap();
    assert_eq!(
        dynamic_binary_to_value(&bytes, &field),
        Some(acacia_binary::Value::Array(vec![aggregate_value(
            5, 2.5, target, "ok"
        )]))
    );

    let missing = acacia_binary::Value::Array(vec![acacia_binary::Value::Table(acacia_binary::Table::new())]);
    assert_eq!(dynamic_value_to_binary(&missing, &field), None);
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(dynamic_binary_to_value(&trailing, &field), None);
    let mut wrong_body_len = bytes;
    wrong_body_len[4..8].copy_from_slice(&1i32.to_le_bytes());
    assert_eq!(dynamic_binary_to_value(&wrong_body_len, &field), None);
}

#[test]
fn aggregate_hash_normalization_canonicalizes_float_zero_and_nan() {
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: vec![AggregateLeaf {
            path: "Value".to_owned(),
            tag: DYNAMIC_TAG_F32,
            former_names: Vec::new(),
        }],
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
    };
    let aggregate = |value| {
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Value".to_owned(),
            acacia_binary::Value::Float(value),
        )]))
    };
    let values = acacia_binary::Value::Array(vec![
        aggregate(0.0),
        aggregate(-0.0),
        aggregate(f64::from(f32::from_bits(0x7fc0_0001))),
        aggregate(f64::from(f32::from_bits(0x7fc0_1234))),
    ]);
    let bytes = dynamic_value_to_binary(&values, &field).unwrap();
    assert_eq!(i32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
    assert_eq!(
        dynamic_binary_to_value(&bytes, &field)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn aggregate_wire_validation_rejects_noncanonical_and_malformed_leaves() {
    let layout = vec![
        AggregateLeaf {
            path: "Number".to_owned(),
            tag: DYNAMIC_TAG_F32,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Enabled".to_owned(),
            tag: DYNAMIC_TAG_BOOL,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Label".to_owned(),
            tag: DYNAMIC_TAG_STRING,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "CodeUnit".to_owned(),
            tag: DYNAMIC_TAG_CHAR,
            former_names: Vec::new(),
        },
    ];
    let aggregate = |float_bits: u32, boolean: u8, string_length: i32, text: &[u8]| {
        let mut body = float_bits.to_le_bytes().to_vec();
        body.push(boolean);
        body.extend_from_slice(&string_length.to_le_bytes());
        body.extend_from_slice(text);
        body.extend_from_slice(&0xd83du16.to_le_bytes());
        let mut payload = (body.len() as i32).to_le_bytes().to_vec();
        payload.extend_from_slice(&body);
        payload
    };

    let canonical = aggregate(0x7fc0_0000, 1, 2, b"ok");
    assert!(validate_dynamic_role_payload(
        &canonical,
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate((-0.0f32).to_bits(), 1, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0x7fc0_1234, 1, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 2, 2, b"ok"),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 1, -2, b""),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &aggregate(0, 1, 2, &[0xc3, 0x28]),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));

    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Array,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_owned(),
        element_layout: layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut array = 1i32.to_le_bytes().to_vec();
    array.extend_from_slice(&canonical);
    assert!(validate_dynamic_field_payload(&array, &field));
    assert_eq!(
        dynamic_binary_to_value(&array, &field)
            .unwrap()
            .as_array()
            .unwrap()[0]
            .as_table()
            .unwrap()["CodeUnit"]
            .as_integer(),
        Some(0xd83d),
        "C# char is a raw UTF-16 code unit, including lone surrogates"
    );

    let mut trailing = array;
    trailing.push(0);
    assert!(!validate_dynamic_field_payload(&trailing, &field));
}

#[test]
fn f64_vector4_and_quaternion_wire_validation_enforces_canonical_aggregates_only() {
    let f64_list = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_F64,
        key_tag: 0,
        value_tag: 0,
        name: "Doubles".to_owned(),
    };
    let non_canonical_f64_list = [
        1i32.to_le_bytes().as_slice(),
        &(-0.0f64).to_le_bytes(),
    ]
    .concat();
    assert!(validate_dynamic_field_payload(&non_canonical_f64_list, &f64_list));

    for (tag, name) in [
        (DYNAMIC_TAG_VECTOR4, "Vec4s"),
        (DYNAMIC_TAG_QUATERNION, "Quats"),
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
            name: name.to_owned(),
        };
        let mut payload = 1i32.to_le_bytes().to_vec();
        payload.extend_from_slice(&1.0f32.to_le_bytes());
        payload.extend_from_slice(&(-0.0f32).to_le_bytes());
        payload.extend_from_slice(&3.0f32.to_le_bytes());
        payload.extend_from_slice(&4.0f32.to_le_bytes());
        assert!(validate_dynamic_field_payload(&payload, &field));
    }

    let layout = vec![
        AggregateLeaf {
            path: "Double".to_owned(),
            tag: DYNAMIC_TAG_F64,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Vec4".to_owned(),
            tag: DYNAMIC_TAG_VECTOR4,
            former_names: Vec::new(),
        },
        AggregateLeaf {
            path: "Quat".to_owned(),
            tag: DYNAMIC_TAG_QUATERNION,
            former_names: Vec::new(),
        },
    ];
    let build_aggregate = |double_bits: u64, vec4_lane: u32, quat_lane: u32| {
        let mut body = double_bits.to_le_bytes().to_vec();
        for bits in [1.0f32.to_bits(), vec4_lane, 3.0f32.to_bits(), 4.0f32.to_bits()] {
            body.extend_from_slice(&bits.to_le_bytes());
        }
        for bits in [0u32, 0u32, quat_lane, 1.0f32.to_bits()] {
            body.extend_from_slice(&bits.to_le_bytes());
        }
        let mut payload = (body.len() as i32).to_le_bytes().to_vec();
        payload.extend_from_slice(&body);
        payload
    };

    let canonical = build_aggregate(1.5f64.to_bits(), 2.0f32.to_bits(), 0u32);
    assert!(validate_dynamic_role_payload(
        &canonical,
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &build_aggregate((-0.0f64).to_bits(), 2.0f32.to_bits(), 0u32),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &build_aggregate(0x7ff8_0000_0000_0001, 2.0f32.to_bits(), 0u32),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &build_aggregate(1.5f64.to_bits(), (-0.0f32).to_bits(), 0u32),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
    assert!(!validate_dynamic_role_payload(
        &build_aggregate(1.5f64.to_bits(), 2.0f32.to_bits(), 0x7fc0_0001),
        DYNAMIC_TAG_AGGREGATE,
        &layout
    ));
}

#[test]
fn fixed_aggregate_leaves_accept_authored_nested_tables() {
    let fields = vec![FieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        type_tag: DYNAMIC_TAG_I32,
        ecs_offset: 0,
        name: "Stats.Nested.Count".to_owned(),
    }];
    let authored: acacia_binary::Table = toml::from_str(
        r#"
[Stats.Nested]
Count = 42
"#,
    )
    .unwrap();
    let blob = value_table_to_blob(&authored, &fields, 4);
    assert_eq!(i32::from_le_bytes(blob.try_into().unwrap()), 42);

    let mut strict_blob = vec![0; 4];
    try_apply_value_table_to_blob(&authored, &fields, &mut strict_blob).unwrap();
    assert_eq!(i32::from_le_bytes(strict_blob.try_into().unwrap()), 42);
}

#[test]
fn aggregate_node_refs_remap_in_dictionary_keys_and_values() {
    let old = "12345678-1234-5678-9abc-def012345678";
    let new = "87654321-4321-8765-cba9-876543210fed";
    let layout = vec![AggregateLeaf {
        path: "Nested.Target".to_owned(),
        tag: FIELD_TAG_NODE_REF,
        former_names: Vec::new(),
    }];
    let field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: layout.clone(),
        value_layout: layout,
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
    };
    let role = || {
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Nested.Target".to_owned(),
            acacia_binary::Value::String(old.to_owned()),
        )]))
    };
    let mut value = acacia_binary::Value::Array(vec![dictionary_row(role(), role())]);
    remap_dynamic_node_refs(&mut value, &field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    let row = value.as_array().unwrap()[0].as_table().unwrap();
    for role_name in ["Key", "Value"] {
        assert_eq!(
            row.get(role_name)
                .unwrap()
                .as_table()
                .unwrap()
                .get("Nested.Target")
                .and_then(acacia_binary::Value::as_str),
            Some(new)
        );
    }

    let mut positional = acacia_binary::Value::Array(vec![acacia_binary::Value::Array(vec![role(), role()])]);
    remap_dynamic_node_refs(&mut positional, &field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    for role in positional.as_array().unwrap()[0].as_array().unwrap() {
        assert_eq!(
            role.as_table()
                .unwrap()
                .get("Nested.Target")
                .and_then(acacia_binary::Value::as_str),
            Some(new)
        );
    }

    let direct_field = DynamicFieldEntry { former_names: Vec::new(),
        replication: Default::default(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_STRING,
        value_tag: FIELD_TAG_NODE_REF,
        name: "Direct".to_owned(),
    };
    let mut string_keyed = acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
        "target".to_owned(),
        acacia_binary::Value::String(old.to_owned()),
    )]));
    remap_dynamic_node_refs(&mut string_keyed, &direct_field, |stored| {
        (stored == old).then(|| new.to_owned())
    });
    assert_eq!(
        string_keyed
            .as_table()
            .unwrap()
            .get("target")
            .and_then(acacia_binary::Value::as_str),
        Some(new)
    );
}

#[test]
fn field_map_instances_have_process_unique_identities() {
    let first = FieldMapResource::new();
    let second = FieldMapResource::new();

    assert_ne!(first.instance_id(), 0);
    assert_ne!(first.instance_id(), second.instance_id());
}
