#[test]
fn live_fixed_and_dynamic_conversion_matrix_matches_decisions() {
    use acacia_binary::Value;

    let uuid_text = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";
    let fields = vec![
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_F32,
            ecs_offset: 0,
            name: "FromDouble".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_F32,
            ecs_offset: 4,
            name: "FromInt".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I16,
            ecs_offset: 8,
            name: "Narrowed".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 12,
            name: "FromFloat".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_QUATERNION,
            ecs_offset: 16,
            name: "Rot".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_ASSET_REF,
            ecs_offset: 32,
            name: "Asset".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 48,
            name: "NodeFromUuid".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_ASSET_REF,
            ecs_offset: 64,
            name: "AssetFromNode".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: FIELD_TAG_REFERENCE_RID,
            ecs_offset: 80,
            name: "RefFromInt".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 88,
            name: "IntFromRef".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_U64,
            ecs_offset: 96,
            name: "U64FromString".to_owned(),
        },
        FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 104,
            name: "FromChar".to_owned(),
        },
    ];
    let mut default_blob = vec![0u8; 112];
    default_blob[8..10].copy_from_slice(&7i16.to_le_bytes());
    default_blob[12..16].copy_from_slice(&11i32.to_le_bytes());
    default_blob[88..92].copy_from_slice(&13i32.to_le_bytes());
    default_blob[96..104].copy_from_slice(&19u64.to_le_bytes());
    let entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x8888,
        layout_fingerprint: 0,
        blob_size: 112,
        blob_alignment: 8,
        fields: fields.clone(),
        dynamic_fields: Vec::new(),
        default_blob: default_blob.clone(),
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let field_map = FieldMapResource::from_entries(vec![entry.clone()]);
    let old_types = LiveScriptFieldTypes::from_iter_fields([
        ("FromDouble".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_F64)),
        ("FromInt".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_I32)),
        ("Narrowed".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_I32)),
        ("FromFloat".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_F32)),
        ("Rot".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_VECTOR4)),
        ("Asset".to_owned(), LiveFieldType::scalar(FIELD_TAG_ASSET_REF)),
        ("NodeFromUuid".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_STRING)),
        ("AssetFromNode".to_owned(), LiveFieldType::scalar(FIELD_TAG_NODE_REF)),
        ("RefFromInt".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_I32)),
        (
            "IntFromRef".to_owned(),
            LiveFieldType::Scalar(LiveRoleType::reference(Some("Game.IAura".to_owned()))),
        ),
        ("U64FromString".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_STRING)),
        ("FromChar".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_CHAR)),
    ]);

    let table = acacia_binary::Table::from([
        ("FromDouble".to_owned(), Value::Float(0.1)),
        ("FromInt".to_owned(), Value::Integer(16_777_217)),
        ("Narrowed".to_owned(), Value::Integer(100_000)),
        ("FromFloat".to_owned(), Value::Float(2.0)),
        (
            "Rot".to_owned(),
            Value::Array(vec![
                Value::Float(0.0),
                Value::Float(0.0),
                Value::Float(0.0),
                Value::Float(1.0),
            ]),
        ),
        ("Asset".to_owned(), Value::String(uuid_text.to_owned())),
        ("NodeFromUuid".to_owned(), Value::String(uuid_text.to_owned())),
        ("AssetFromNode".to_owned(), Value::String(uuid_text.to_owned())),
        ("RefFromInt".to_owned(), Value::Integer(1)),
        ("IntFromRef".to_owned(), Value::Integer(2)),
        ("U64FromString".to_owned(), Value::String("42".to_owned())),
        ("FromChar".to_owned(), Value::Integer(65)),
    ]);

    let mut blob = default_blob;
    let fallbacks = apply_live_value_table_to_blob(&table, &entry, &field_map, &old_types, None, &mut blob).unwrap();
    let decoded = blob_to_value_table(&blob, &fields);

    assert_eq!(decoded["FromDouble"], acacia_binary::f32_to_value(0.1f64 as f32));
    assert_eq!(decoded["FromInt"], acacia_binary::f32_to_value(16_777_217i32 as f32));
    assert_eq!(decoded["Narrowed"], Value::Integer(7));
    assert_eq!(decoded["FromFloat"], Value::Integer(11));
    assert_eq!(
        decoded["Rot"],
        Value::Array(vec![
            acacia_binary::f32_to_value(0.0),
            acacia_binary::f32_to_value(0.0),
            acacia_binary::f32_to_value(0.0),
            acacia_binary::f32_to_value(1.0),
        ])
    );
    assert_eq!(decoded["Asset"], Value::String(uuid_text.to_owned()));
    assert_eq!(decoded["NodeFromUuid"], Value::String(String::new()));
    assert_eq!(decoded["AssetFromNode"], Value::String(String::new()));
    assert_eq!(decoded["RefFromInt"], Value::Integer(0));
    assert_eq!(decoded["IntFromRef"], Value::Integer(13));
    assert_eq!(decoded["U64FromString"], Value::Integer(19));
    assert_eq!(decoded["FromChar"], Value::Integer(65));

    let names: Vec<_> = fallbacks
        .iter()
        .map(|f| (f.field.as_str(), f.from_type.as_str(), f.to_type.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("Narrowed", "int", "short"),
            ("FromFloat", "float", "int"),
            ("NodeFromUuid", "string", "NodeRef"),
            ("AssetFromNode", "NodeRef", "AssetRef"),
            ("RefFromInt", "int", "[Reference]"),
            ("IntFromRef", "[Reference] Game.IAura", "int"),
            ("U64FromString", "string", "ulong"),
        ]
    );

    let list_short = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I16,
        key_tag: 0,
        value_tag: 0,
        name: "Scores".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let dyn_old = LiveScriptFieldTypes::from_iter_fields([
        (
            "Scores".to_owned(),
            LiveFieldType::List(LiveRoleType::scalar(DYNAMIC_TAG_I32)),
        ),
        ("Tag".to_owned(), LiveFieldType::scalar(FIELD_TAG_NODE_REF)),
    ]);
    let ok_list = Value::Array(vec![Value::Integer(1), Value::Integer(2)]);
    let bytes = live_dynamic_value_to_binary(&ok_list, &list_short, &field_map, entry.type_id, &dyn_old, None).unwrap();
    assert_eq!(dynamic_binary_to_value(&bytes, &list_short), Some(ok_list));

    let bad_list = Value::Array(vec![Value::Integer(1), Value::Integer(100_000)]);
    let err =
        live_dynamic_value_to_binary(&bad_list, &list_short, &field_map, entry.type_id, &dyn_old, None).unwrap_err();
    assert_eq!(
        err,
        LiveFieldFallback {
            field: "Scores".to_owned(),
            from_type: "List<int>".to_owned(),
            to_type: "List<short>".to_owned(),
        }
    );

    let string_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Tag".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let ref_to_string = live_dynamic_value_to_binary(
        &Value::String(uuid_text.to_owned()),
        &string_field,
        &field_map,
        entry.type_id,
        &dyn_old,
        None,
    )
    .unwrap_err();
    assert_eq!(
        ref_to_string,
        LiveFieldFallback {
            field: "Tag".to_owned(),
            from_type: "NodeRef".to_owned(),
            to_type: "string".to_owned(),
        }
    );

    let u64_entry = crate::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0x8889,
        layout_fingerprint: 0,
        blob_size: 40,
        blob_alignment: 8,
        fields: vec![
            FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_F64,
                ecs_offset: 0,
                name: "BigToDouble".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I64,
                ecs_offset: 8,
                name: "BigToI64".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 16,
                name: "BoolToInt".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_BOOL,
                ecs_offset: 20,
                name: "IntToBool".to_owned(),
            },
            FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: DYNAMIC_TAG_VECTOR3,
                ecs_offset: 24,
                name: "Vec4ToVec3".to_owned(),
            },
        ],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 40],
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let u64_map = FieldMapResource::from_entries(vec![u64_entry.clone()]);
    let u64_old = LiveScriptFieldTypes::from_iter_fields([
        ("BigToDouble".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_U64)),
        ("BigToI64".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_U64)),
        ("BoolToInt".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_BOOL)),
        ("IntToBool".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_I32)),
        ("Vec4ToVec3".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_VECTOR4)),
    ]);
    let u64_table = acacia_binary::Table::from([
        ("BigToDouble".to_owned(), acacia_binary::u64_to_value(u64::MAX)),
        ("BigToI64".to_owned(), acacia_binary::u64_to_value(u64::MAX)),
        ("BoolToInt".to_owned(), Value::Boolean(true)),
        ("IntToBool".to_owned(), Value::Integer(1)),
        (
            "Vec4ToVec3".to_owned(),
            Value::Array(vec![
                Value::Float(1.0),
                Value::Float(2.0),
                Value::Float(3.0),
                Value::Float(4.0),
            ]),
        ),
    ]);
    let mut u64_blob = vec![0u8; 40];
    let u64_fallbacks =
        apply_live_value_table_to_blob(&u64_table, &u64_entry, &u64_map, &u64_old, None, &mut u64_blob).unwrap();
    assert_eq!(f64::from_le_bytes(u64_blob[0..8].try_into().unwrap()), u64::MAX as f64);
    assert_eq!(
        u64_fallbacks
            .iter()
            .map(|f| (f.field.as_str(), f.from_type.as_str(), f.to_type.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("BigToI64", "ulong", "long"),
            ("BoolToInt", "bool", "int"),
            ("IntToBool", "int", "bool"),
            ("Vec4ToVec3", "Vector4", "Vector3"),
        ]
    );

    let dict_float = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: DYNAMIC_TAG_F32,
        name: "Weights".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let dict_old = LiveScriptFieldTypes::from_iter_fields([
        (
            "Weights".to_owned(),
            LiveFieldType::Dictionary {
                key: LiveRoleType::scalar(DYNAMIC_TAG_I32),
                value: LiveRoleType::scalar(DYNAMIC_TAG_F64),
            },
        ),
        ("NullString".to_owned(), LiveFieldType::scalar(DYNAMIC_TAG_STRING)),
    ]);
    let ok_dict = Value::Array(vec![dictionary_row(Value::Integer(1), Value::Float(0.1))]);
    let ok_dict_bytes =
        live_dynamic_value_to_binary(&ok_dict, &dict_float, &field_map, entry.type_id, &dict_old, None).unwrap();
    assert_eq!(
        dynamic_binary_to_value(&ok_dict_bytes, &dict_float),
        Some(Value::Array(vec![dictionary_row(
            Value::Integer(1),
            acacia_binary::f32_to_value(0.1f64 as f32),
        )]))
    );
    let overflow_dict = Value::Array(vec![dictionary_row(Value::Integer(1), Value::Float(1e300))]);
    assert_eq!(
        live_dynamic_value_to_binary(&overflow_dict, &dict_float, &field_map, entry.type_id, &dict_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Weights".to_owned(),
            from_type: "Dictionary<int, double>".to_owned(),
            to_type: "Dictionary<int, float>".to_owned(),
        }
    );
    let list_from_null_str = DynamicFieldEntry {
        name: "NullString".to_owned(),
        ..list_short.clone()
    };
    assert_eq!(
        live_dynamic_value_to_binary(
            &null_value(),
            &list_from_null_str,
            &field_map,
            entry.type_id,
            &dict_old,
            None,
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "NullString".to_owned(),
            from_type: "string".to_owned(),
            to_type: "List<short>".to_owned(),
        }
    );
}
