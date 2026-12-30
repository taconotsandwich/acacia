#[test]
fn live_struct_collections_keep_elements_across_gained_lost_renamed_and_converted_fields() {
    use acacia_binary::{Table, Value};

    use super::{DYNAMIC_TAG_U8, LiveAggregateLeafType, canonicalize_authored_script_table};

    fn leaf(path: &str, tag: u8) -> AggregateLeaf {
        AggregateLeaf {
            path: path.to_owned(),
            tag,
            former_names: Vec::new(),
        }
    }

    fn renamed_leaf(path: &str, tag: u8, former: &[&str]) -> AggregateLeaf {
        AggregateLeaf {
            path: path.to_owned(),
            tag,
            former_names: former.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn old_leaf(path: &str, tag: u8) -> LiveAggregateLeafType {
        LiveAggregateLeafType {
            path: path.to_owned(),
            tag,
            reference_contract: None,
        }
    }

    fn struct_role(leaves: Vec<LiveAggregateLeafType>) -> LiveRoleType {
        LiveRoleType {
            tag: DYNAMIC_TAG_AGGREGATE,
            reference_contract: None,
            aggregate_leaves: leaves,
        }
    }

    let owner_type_id = 0x9101;
    let field_map = FieldMapResource::from_entries(vec![]);

    let evolved_layout = vec![
        leaf("Name", DYNAMIC_TAG_STRING),
        renamed_leaf("Power", DYNAMIC_TAG_F32, &["OldPower"]),
        leaf("Weight", DYNAMIC_TAG_F32),
        leaf("Inner.Tag", DYNAMIC_TAG_STRING),
        leaf("Inner.X", DYNAMIC_TAG_I32),
        leaf("Sub.A", DYNAMIC_TAG_I32),
        leaf("Flat", DYNAMIC_TAG_I32),
    ];

    let old_struct = struct_role(vec![
        old_leaf("Name", DYNAMIC_TAG_STRING),
        old_leaf("OldPower", DYNAMIC_TAG_I32),
        old_leaf("Removed", DYNAMIC_TAG_I32),
        old_leaf("RemovedNull", DYNAMIC_TAG_STRING),
        old_leaf("RemovedNested.Z", DYNAMIC_TAG_I32),
        old_leaf("Sub", DYNAMIC_TAG_I32),
        old_leaf("Flat.Old", DYNAMIC_TAG_I32),
    ]);

    let make_old_item = |name: &str, power: i64| {
        Value::Table(Table::from([
            ("Name".to_owned(), Value::String(name.to_owned())),
            ("OldPower".to_owned(), Value::Integer(power)),
            ("Removed".to_owned(), Value::Integer(999)),
            ("RemovedNull".to_owned(), null_value()),
            ("RemovedNested.Z".to_owned(), Value::Integer(77)),
            ("Sub".to_owned(), Value::Integer(5)),
            ("Flat.Old".to_owned(), Value::Integer(8)),
        ]))
    };

    let make_expected_item = |name: &str, power: f32| {
        Value::Table(Table::from([
            ("Name".to_owned(), Value::String(name.to_owned())),
            ("Power".to_owned(), acacia_binary::f32_to_value(power)),
            ("Weight".to_owned(), acacia_binary::f32_to_value(0.0)),
            ("Inner.Tag".to_owned(), null_value()),
            ("Inner.X".to_owned(), Value::Integer(0)),
            ("Sub.A".to_owned(), Value::Integer(0)),
            ("Flat".to_owned(), Value::Integer(0)),
        ]))
    };

    let list_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Items".to_owned(),
        element_layout: evolved_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let array_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Array,
        name: "ItemArray".to_owned(),
        ..list_field.clone()
    };
    let scalar_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Featured".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: evolved_layout.clone(),
    };

    let old_types = LiveScriptFieldTypes::from_iter_fields([
        ("Items".to_owned(), LiveFieldType::List(old_struct.clone())),
        ("ItemArray".to_owned(), LiveFieldType::List(old_struct.clone())),
        ("Featured".to_owned(), LiveFieldType::Scalar(old_struct.clone())),
    ]);

    let raw_list = Value::Array(vec![make_old_item("Sword", 10), make_old_item("Axe", 25)]);
    let expected_list = Value::Array(vec![make_expected_item("Sword", 10.0), make_expected_item("Axe", 25.0)]);

    let list_bytes =
        live_dynamic_value_to_binary(&raw_list, &list_field, &field_map, owner_type_id, &old_types, None)
            .expect("list of evolved structs must keep elements");
    assert!(validate_dynamic_field_payload(&list_bytes, &list_field));
    assert_eq!(dynamic_binary_to_value(&list_bytes, &list_field), Some(expected_list.clone()));

    let array_bytes =
        live_dynamic_value_to_binary(&raw_list, &array_field, &field_map, owner_type_id, &old_types, None)
            .expect("list->array conversion with evolved structs must keep elements");
    assert!(validate_dynamic_field_payload(&array_bytes, &array_field));
    assert_eq!(dynamic_binary_to_value(&array_bytes, &array_field), Some(expected_list));

    let nested_raw_list = Value::Array(vec![Value::Table(Table::from([
        ("Name".to_owned(), Value::String("Nested".to_owned())),
        ("OldPower".to_owned(), Value::Integer(12)),
        (
            "Inner".to_owned(),
            Value::Table(Table::from([
                ("Tag".to_owned(), Value::String("ignored-stray".to_owned())),
                ("X".to_owned(), Value::Integer(99)),
            ])),
        ),
        ("RemovedGroup".to_owned(), Value::Table(Table::new())),
    ]))]);
    let nested_bytes =
        live_dynamic_value_to_binary(&nested_raw_list, &list_field, &field_map, owner_type_id, &old_types, None)
            .expect("nested tables flatten and stray keys for newly added leaves take defaults");
    assert_eq!(
        dynamic_binary_to_value(&nested_bytes, &list_field),
        Some(Value::Array(vec![make_expected_item("Nested", 12.0)]))
    );

    let untyped_nested_list = Value::Array(vec![Value::Table(Table::from([
        ("Name".to_owned(), Value::String("Nested".to_owned())),
        ("Power".to_owned(), Value::Integer(12)),
        (
            "Inner".to_owned(),
            Value::Table(Table::from([
                ("Tag".to_owned(), Value::String("kept".to_owned())),
                ("X".to_owned(), Value::Integer(9)),
            ])),
        ),
    ]))]);
    let untyped_nested_bytes = live_dynamic_value_to_binary(
        &untyped_nested_list,
        &list_field,
        &field_map,
        owner_type_id,
        &LiveScriptFieldTypes::new(),
        None,
    )
    .expect("nested aggregate tables flatten into dotted leaf paths");
    assert_eq!(
        dynamic_binary_to_value(&untyped_nested_bytes, &list_field),
        Some(Value::Array(vec![Value::Table(Table::from([
            ("Name".to_owned(), Value::String("Nested".to_owned())),
            ("Power".to_owned(), acacia_binary::f32_to_value(12.0)),
            ("Weight".to_owned(), acacia_binary::f32_to_value(0.0)),
            ("Inner.Tag".to_owned(), Value::String("kept".to_owned())),
            ("Inner.X".to_owned(), Value::Integer(9)),
            ("Sub.A".to_owned(), Value::Integer(0)),
            ("Flat".to_owned(), Value::Integer(0)),
        ]))]))
    );

    let empty_bytes = live_dynamic_value_to_binary(
        &Value::Array(Vec::new()),
        &list_field,
        &field_map,
        owner_type_id,
        &old_types,
        None,
    )
    .expect("empty evolved struct list stays empty");
    assert_eq!(
        dynamic_binary_to_value(&empty_bytes, &list_field),
        Some(Value::Array(Vec::new()))
    );

    let null_bytes = live_dynamic_value_to_binary(
        &null_value(),
        &list_field,
        &field_map,
        owner_type_id,
        &old_types,
        None,
    )
    .expect("null evolved struct list stays null");
    assert_eq!(dynamic_binary_to_value(&null_bytes, &list_field), Some(null_value()));

    let entry_for_canon = FieldBlobEntry {
        network_schema_id: 0,
        type_id: owner_type_id,
        layout_fingerprint: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![scalar_field.clone()],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    let raw_table = Table::from([("Featured".to_owned(), make_old_item("Relic", 42))]);
    let canonical = canonicalize_authored_script_table(&raw_table, &entry_for_canon).unwrap();
    let scalar_bytes = live_dynamic_value_to_binary(
        &canonical["Featured"],
        &scalar_field,
        &field_map,
        owner_type_id,
        &old_types,
        None,
    )
    .expect("scalar evolved struct must keep surviving leaves");
    assert!(validate_dynamic_field_payload(&scalar_bytes, &scalar_field));
    assert_eq!(
        dynamic_binary_to_value(&scalar_bytes, &scalar_field),
        Some(make_expected_item("Relic", 42.0))
    );

    let key_old = struct_role(vec![old_leaf("Id", DYNAMIC_TAG_I32), old_leaf("Sub", DYNAMIC_TAG_I32)]);
    let key_new_layout = vec![leaf("Id", DYNAMIC_TAG_I32), leaf("Note", DYNAMIC_TAG_STRING)];
    let set_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "KeySet".to_owned(),
        element_layout: key_new_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let dict_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
        element_layout: Vec::new(),
        key_layout: key_new_layout,
        value_layout: evolved_layout,
    };
    let hash_old_types = LiveScriptFieldTypes::from_iter_fields([
        ("KeySet".to_owned(), LiveFieldType::Set(key_old.clone())),
        (
            "Lookup".to_owned(),
            LiveFieldType::Dictionary {
                key: key_old,
                value: old_struct,
            },
        ),
    ]);

    let colliding_keys = Value::Array(vec![
        Value::Table(Table::from([
            ("Id".to_owned(), Value::Integer(1)),
            ("Sub".to_owned(), Value::Integer(10)),
        ])),
        Value::Table(Table::from([
            ("Id".to_owned(), Value::Integer(1)),
            ("Sub".to_owned(), Value::Integer(20)),
        ])),
    ]);
    let set_bytes =
        live_dynamic_value_to_binary(&colliding_keys, &set_field, &field_map, owner_type_id, &hash_old_types, None)
            .expect("set of structs losing a field must normalize cleanly");
    assert!(validate_dynamic_field_payload(&set_bytes, &set_field));
    assert_eq!(
        dynamic_binary_to_value(&set_bytes, &set_field),
        Some(Value::Array(vec![Value::Table(Table::from([
            ("Id".to_owned(), Value::Integer(1)),
            ("Note".to_owned(), null_value()),
        ]))]))
    );

    let dict_rows = Value::Array(vec![
        dictionary_row(
            Value::Table(Table::from([
                ("Id".to_owned(), Value::Integer(1)),
                ("Sub".to_owned(), Value::Integer(10)),
            ])),
            make_old_item("First", 1),
        ),
        dictionary_row(
            Value::Table(Table::from([
                ("Id".to_owned(), Value::Integer(1)),
                ("Sub".to_owned(), Value::Integer(20)),
            ])),
            make_old_item("Second", 2),
        ),
        dictionary_row(
            Value::Table(Table::from([
                ("Id".to_owned(), Value::Integer(2)),
                ("Sub".to_owned(), Value::Integer(30)),
            ])),
            make_old_item("Third", 3),
        ),
    ]);
    let dict_bytes =
        live_dynamic_value_to_binary(&dict_rows, &dict_field, &field_map, owner_type_id, &hash_old_types, None)
            .expect("dictionary with evolved key and value structs must keep entries");
    assert!(validate_dynamic_field_payload(&dict_bytes, &dict_field));
    assert_eq!(
        dynamic_binary_to_value(&dict_bytes, &dict_field),
        Some(Value::Array(vec![
            dictionary_row(
                Value::Table(Table::from([
                    ("Id".to_owned(), Value::Integer(1)),
                    ("Note".to_owned(), null_value()),
                ])),
                make_expected_item("Second", 2.0),
            ),
            dictionary_row(
                Value::Table(Table::from([
                    ("Id".to_owned(), Value::Integer(2)),
                    ("Note".to_owned(), null_value()),
                ])),
                make_expected_item("Third", 3.0),
            ),
        ]))
    );

    let all_defaults_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "AllDefaults".to_owned(),
        element_layout: vec![
            leaf("Kept", DYNAMIC_TAG_I32),
            leaf("F32", DYNAMIC_TAG_F32),
            leaf("I32", DYNAMIC_TAG_I32),
            leaf("Bool", DYNAMIC_TAG_BOOL),
            leaf("F64", DYNAMIC_TAG_F64),
            leaf("I64", DYNAMIC_TAG_I64),
            leaf("I16", DYNAMIC_TAG_I16),
            leaf("U32", DYNAMIC_TAG_U32),
            leaf("U64", DYNAMIC_TAG_U64),
            leaf("Vec2", DYNAMIC_TAG_VECTOR2),
            leaf("Vec3", DYNAMIC_TAG_VECTOR3),
            leaf("Vec4", DYNAMIC_TAG_VECTOR4),
            leaf("Quat", DYNAMIC_TAG_QUATERNION),
            leaf("U8", DYNAMIC_TAG_U8),
            leaf("Str", DYNAMIC_TAG_STRING),
            leaf("I8", DYNAMIC_TAG_I8),
            leaf("U16", DYNAMIC_TAG_U16),
            leaf("Char", DYNAMIC_TAG_CHAR),
            leaf("Asset", FIELD_TAG_ASSET_REF),
            leaf("Node", FIELD_TAG_NODE_REF),
            leaf("Ref", FIELD_TAG_REFERENCE_RID),
        ],
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let all_defaults_old = LiveScriptFieldTypes::from_iter_fields([(
        "AllDefaults".to_owned(),
        LiveFieldType::List(struct_role(vec![old_leaf("Kept", DYNAMIC_TAG_I32)])),
    )]);
    let one = Value::Array(vec![Value::Table(Table::from([(
        "Kept".to_owned(),
        Value::Integer(7),
    )]))]);
    let all_bytes = live_dynamic_value_to_binary(
        &one,
        &all_defaults_field,
        &field_map,
        owner_type_id,
        &all_defaults_old,
        None,
    )
    .expect("every supported scalar tag must initialize cleanly to its C# default");
    assert!(validate_dynamic_field_payload(&all_bytes, &all_defaults_field));
    let decoded_all = dynamic_binary_to_value(&all_bytes, &all_defaults_field).unwrap();
    let row = decoded_all.as_array().unwrap()[0].as_table().unwrap();
    assert_eq!(row["Kept"], Value::Integer(7));
    assert_eq!(row["F32"], acacia_binary::f32_to_value(0.0));
    assert_eq!(row["I32"], Value::Integer(0));
    assert_eq!(row["Bool"], Value::Boolean(false));
    assert_eq!(row["F64"], Value::Float(0.0));
    assert_eq!(row["I64"], Value::Integer(0));
    assert_eq!(row["I16"], Value::Integer(0));
    assert_eq!(row["U32"], Value::Integer(0));
    assert_eq!(row["U64"], Value::Integer(0));
    assert_eq!(row["Vec2"], Value::Array(vec![acacia_binary::f32_to_value(0.0); 2]));
    assert_eq!(row["Vec3"], Value::Array(vec![acacia_binary::f32_to_value(0.0); 3]));
    assert_eq!(row["Vec4"], Value::Array(vec![acacia_binary::f32_to_value(0.0); 4]));
    assert_eq!(row["Quat"], Value::Array(vec![acacia_binary::f32_to_value(0.0); 4]));
    assert_eq!(row["U8"], Value::Integer(0));
    assert_eq!(row["Str"], null_value());
    assert_eq!(row["I8"], Value::Integer(0));
    assert_eq!(row["U16"], Value::Integer(0));
    assert_eq!(row["Char"], Value::Integer(0));
    assert_eq!(row["Asset"], Value::String(String::new()));
    assert_eq!(row["Node"], Value::String(String::new()));
    assert_eq!(row["Ref"], Value::Integer(0));
}

#[test]
fn live_struct_fallbacks_name_the_changed_leaf_never_struct_to_struct() {
    use acacia_binary::{Table, Value};

    use super::LiveAggregateLeafType;
    use crate::{ReferenceId, ScriptReferenceTable};

    fn leaf(path: &str, tag: u8) -> AggregateLeaf {
        AggregateLeaf {
            path: path.to_owned(),
            tag,
            former_names: Vec::new(),
        }
    }

    fn old_leaf(path: &str, tag: u8, contract: Option<&str>) -> LiveAggregateLeafType {
        LiveAggregateLeafType {
            path: path.to_owned(),
            tag,
            reference_contract: contract.map(str::to_owned),
        }
    }

    fn struct_role(leaves: Vec<LiveAggregateLeafType>) -> LiveRoleType {
        LiveRoleType {
            tag: DYNAMIC_TAG_AGGREGATE,
            reference_contract: None,
            aggregate_leaves: leaves,
        }
    }

    let owner_type_id = 0x9102;
    let contract_b_id = ReferenceContractId(0);
    let impl_a_type_id = 0xA001;
    let impl_b_type_id = 0xB002;
    let ref_type_a = ReferenceTypeEntry {
        full_name: "Game.ImplA".to_owned(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            network_schema_id: 0,
            type_id: impl_a_type_id,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: DYNAMIC_TAG_I32,
                replication: Default::default(),
                ecs_offset: 0,
                name: "V".to_owned(),
                former_names: Vec::new(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        },
    };
    let ref_type_b = ReferenceTypeEntry {
        full_name: "Game.ImplB".to_owned(),
        factory_eligible: true,
        field_blob: FieldBlobEntry {
            network_schema_id: 0,
            type_id: impl_b_type_id,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: DYNAMIC_TAG_I32,
                replication: Default::default(),
                ecs_offset: 0,
                name: "V".to_owned(),
                former_names: Vec::new(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        },
    };
    let ref_list_field = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "RefItems".to_owned(),
        element_layout: vec![leaf("Ref", FIELD_TAG_REFERENCE_RID)],
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let script_entry = FieldBlobEntry {
        network_schema_id: 0,
        type_id: owner_type_id,
        layout_fingerprint: 0,
        blob_size: 8,
        blob_alignment: 8,
        fields: vec![FieldEntry {
            type_tag: FIELD_TAG_REFERENCE_RID,
            replication: Default::default(),
            ecs_offset: 0,
            name: "OtherRef".to_owned(),
            former_names: Vec::new(),
        }],
        dynamic_fields: vec![ref_list_field.clone()],
        default_blob: vec![0; 8],
        dynamic_defaults: Vec::new(),
    };
    let metadata = crate::field_map::reflection::seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![script_entry],
        reference_types: vec![ref_type_a, ref_type_b],
        reference_contracts: vec![
            ReferenceContract {
                declared_type: "Game.IB".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ImplB".to_owned(),
                    type_id: impl_b_type_id,
                }],
            },
            ReferenceContract {
                declared_type: "Game.IA".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ImplA".to_owned(),
                    type_id: impl_a_type_id,
                }],
            },
        ],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id,
                field_name: "RefItems".to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Ref".to_owned()),
                },
                contract_id: contract_b_id,
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id,
                field_name: "OtherRef".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(1),
            },
        ],
    })
    .unwrap();
    let field_map = FieldMapResource::from_metadata(metadata);

    let mut ref_table = ScriptReferenceTable::new(field_map.reference_schema());
    let rid_a = ref_table.create(impl_a_type_id).unwrap();
    let rid_b = ref_table.create(impl_b_type_id).unwrap();
    assert_ne!(rid_a, ReferenceId::NULL);
    assert_ne!(rid_b, ReferenceId::NULL);

    let list_retyped = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Items".to_owned(),
        element_layout: vec![leaf("Name", DYNAMIC_TAG_STRING), leaf("Score", DYNAMIC_TAG_STRING)],
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let list_narrowed = DynamicFieldEntry {
        element_layout: vec![leaf("Name", DYNAMIC_TAG_STRING), leaf("Score", DYNAMIC_TAG_I16)],
        ..list_retyped.clone()
    };
    let array_nested = DynamicFieldEntry {
        kind: DynamicFieldKind::Array,
        name: "Entries".to_owned(),
        element_layout: vec![leaf("Inner.Flag", DYNAMIC_TAG_I32)],
        ..list_retyped.clone()
    };
    let set_retyped = DynamicFieldEntry {
        kind: DynamicFieldKind::Set,
        name: "Tags".to_owned(),
        element_layout: vec![leaf("Label", DYNAMIC_TAG_I32)],
        ..list_retyped.clone()
    };
    let scalar_retyped = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Stats".to_owned(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: vec![leaf("Score", DYNAMIC_TAG_I32)],
    };
    let dict_key_retyped = DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_AGGREGATE,
        value_tag: DYNAMIC_TAG_AGGREGATE,
        name: "Lookup".to_owned(),
        element_layout: Vec::new(),
        key_layout: vec![leaf("Code", DYNAMIC_TAG_STRING)],
        value_layout: vec![leaf("Score", DYNAMIC_TAG_I32)],
    };
    let dict_val_narrowed = DynamicFieldEntry {
        key_layout: vec![leaf("Code", DYNAMIC_TAG_I32)],
        value_layout: vec![leaf("Score", DYNAMIC_TAG_I16)],
        ..dict_key_retyped.clone()
    };

    let old_types = LiveScriptFieldTypes::from_iter_fields([
        (
            "Items".to_owned(),
            LiveFieldType::List(struct_role(vec![
                old_leaf("Name", DYNAMIC_TAG_STRING, None),
                old_leaf("Score", DYNAMIC_TAG_I32, None),
            ])),
        ),
        (
            "Entries".to_owned(),
            LiveFieldType::Array(struct_role(vec![old_leaf("Inner.Flag", DYNAMIC_TAG_BOOL, None)])),
        ),
        (
            "Tags".to_owned(),
            LiveFieldType::Set(struct_role(vec![old_leaf("Label", DYNAMIC_TAG_STRING, None)])),
        ),
        (
            "Stats".to_owned(),
            LiveFieldType::Scalar(struct_role(vec![old_leaf("Score", DYNAMIC_TAG_F32, None)])),
        ),
        (
            "Lookup".to_owned(),
            LiveFieldType::Dictionary {
                key: struct_role(vec![old_leaf("Code", DYNAMIC_TAG_I32, None)]),
                value: struct_role(vec![old_leaf("Score", DYNAMIC_TAG_I32, None)]),
            },
        ),
        (
            "RefItems".to_owned(),
            LiveFieldType::List(struct_role(vec![old_leaf(
                "Ref",
                FIELD_TAG_REFERENCE_RID,
                Some("Game.IA"),
            )])),
        ),
    ]);

    let sample_item = Value::Array(vec![Value::Table(Table::from([
        ("Name".to_owned(), Value::String("Sword".to_owned())),
        ("Score".to_owned(), Value::Integer(10)),
    ]))]);
    for val in [&sample_item, &Value::Array(Vec::new()), &null_value()] {
        assert_eq!(
            live_dynamic_value_to_binary(val, &list_retyped, &field_map, owner_type_id, &old_types, None).unwrap_err(),
            LiveFieldFallback {
                field: "Items[].Score".to_owned(),
                from_type: "int".to_owned(),
                to_type: "string".to_owned(),
            }
        );
    }

    let overflow_items = Value::Array(vec![
        Value::Table(Table::from([
            ("Name".to_owned(), Value::String("Ok".to_owned())),
            ("Score".to_owned(), Value::Integer(5)),
        ])),
        Value::Table(Table::from([
            ("Name".to_owned(), Value::String("Big".to_owned())),
            ("Score".to_owned(), Value::Integer(100_000)),
        ])),
    ]);
    assert_eq!(
        live_dynamic_value_to_binary(&overflow_items, &list_narrowed, &field_map, owner_type_id, &old_types, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Items[].Score".to_owned(),
            from_type: "int".to_owned(),
            to_type: "short".to_owned(),
        }
    );

    assert_eq!(
        live_dynamic_value_to_binary(
            &Value::Array(vec![Value::Table(Table::from([(
                "Inner.Flag".to_owned(),
                Value::Boolean(true),
            )]))]),
            &array_nested,
            &field_map,
            owner_type_id,
            &old_types,
            None,
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "Entries[].Inner.Flag".to_owned(),
            from_type: "bool".to_owned(),
            to_type: "int".to_owned(),
        }
    );

    assert_eq!(
        live_dynamic_value_to_binary(
            &Value::Array(vec![Value::Table(Table::from([(
                "Label".to_owned(),
                Value::String("boss".to_owned()),
            )]))]),
            &set_retyped,
            &field_map,
            owner_type_id,
            &old_types,
            None,
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "Tags[].Label".to_owned(),
            from_type: "string".to_owned(),
            to_type: "int".to_owned(),
        }
    );

    assert_eq!(
        live_dynamic_value_to_binary(
            &Value::Table(Table::from([("Score".to_owned(), Value::Float(1.5))])),
            &scalar_retyped,
            &field_map,
            owner_type_id,
            &old_types,
            None,
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "Stats.Score".to_owned(),
            from_type: "float".to_owned(),
            to_type: "int".to_owned(),
        }
    );

    let dict_val = Value::Array(vec![dictionary_row(
        Value::Table(Table::from([("Code".to_owned(), Value::Integer(1))])),
        Value::Table(Table::from([("Score".to_owned(), Value::Integer(100_000))])),
    )]);
    assert_eq!(
        live_dynamic_value_to_binary(&dict_val, &dict_key_retyped, &field_map, owner_type_id, &old_types, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Lookup.Key.Code".to_owned(),
            from_type: "int".to_owned(),
            to_type: "string".to_owned(),
        }
    );
    assert_eq!(
        live_dynamic_value_to_binary(&dict_val, &dict_val_narrowed, &field_map, owner_type_id, &old_types, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Lookup.Value.Score".to_owned(),
            from_type: "int".to_owned(),
            to_type: "short".to_owned(),
        }
    );

    let ref_bad = Value::Array(vec![Value::Table(Table::from([(
        "Ref".to_owned(),
        Value::Integer(rid_a.value() as i64),
    )]))]);
    assert_eq!(
        live_dynamic_value_to_binary(
            &ref_bad,
            &ref_list_field,
            &field_map,
            owner_type_id,
            &old_types,
            Some(&ref_table),
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "RefItems[].Ref".to_owned(),
            from_type: "[Reference] Game.IA".to_owned(),
            to_type: "[Reference] Game.IB".to_owned(),
        }
    );

    let ref_ok = Value::Array(vec![
        Value::Table(Table::from([("Ref".to_owned(), Value::Integer(0))])),
        Value::Table(Table::from([("Ref".to_owned(), Value::Integer(rid_b.value() as i64))])),
    ]);
    let ref_bytes = live_dynamic_value_to_binary(
        &ref_ok,
        &ref_list_field,
        &field_map,
        owner_type_id,
        &old_types,
        Some(&ref_table),
    )
    .expect("null and matching-contract RIDs inside struct list must survive contract change");
    assert_eq!(dynamic_binary_to_value(&ref_bytes, &ref_list_field), Some(ref_ok));

    let ref_to_int_field = DynamicFieldEntry {
        element_layout: vec![leaf("Ref", DYNAMIC_TAG_I32)],
        ..ref_list_field.clone()
    };
    assert_eq!(
        live_dynamic_value_to_binary(
            &ref_bad,
            &ref_to_int_field,
            &field_map,
            owner_type_id,
            &old_types,
            Some(&ref_table),
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "RefItems[].Ref".to_owned(),
            from_type: "[Reference] Game.IA".to_owned(),
            to_type: "int".to_owned(),
        }
    );

    let ref_no_contract_old = LiveScriptFieldTypes::from_iter_fields([(
        "RefItems".to_owned(),
        LiveFieldType::List(struct_role(vec![old_leaf("Ref", FIELD_TAG_REFERENCE_RID, None)])),
    )]);
    assert_eq!(
        live_dynamic_value_to_binary(
            &ref_bad,
            &ref_to_int_field,
            &field_map,
            owner_type_id,
            &ref_no_contract_old,
            Some(&ref_table),
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "RefItems[].Ref".to_owned(),
            from_type: "[Reference]".to_owned(),
            to_type: "int".to_owned(),
        }
    );

    let empty_old = LiveScriptFieldTypes::new();
    let bad_untyped = Value::Array(vec![Value::Table(Table::from([
        ("Name".to_owned(), Value::String("Sword".to_owned())),
        ("Score".to_owned(), Value::String("not-a-short".to_owned())),
    ]))]);
    assert_eq!(
        live_dynamic_value_to_binary(&bad_untyped, &list_narrowed, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Items[].Score".to_owned(),
            from_type: "string".to_owned(),
            to_type: "short".to_owned(),
        }
    );

    let null_leaf_untyped = Value::Array(vec![Value::Table(Table::from([
        ("Name".to_owned(), Value::String("Sword".to_owned())),
        ("Score".to_owned(), null_value()),
    ]))]);
    assert_eq!(
        live_dynamic_value_to_binary(
            &null_leaf_untyped,
            &list_narrowed,
            &field_map,
            owner_type_id,
            &empty_old,
            None,
        )
        .unwrap_err(),
        LiveFieldFallback {
            field: "Items[].Score".to_owned(),
            from_type: "null".to_owned(),
            to_type: "short".to_owned(),
        }
    );

    let null_elem = Value::Array(vec![null_value()]);
    assert_eq!(
        live_dynamic_value_to_binary(&null_elem, &list_narrowed, &field_map, owner_type_id, &old_types, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Items[]".to_owned(),
            from_type: "null".to_owned(),
            to_type: "struct".to_owned(),
        }
    );

    let duplicate_nested = Value::Array(vec![Value::Table(Table::from([
        ("Inner.Flag".to_owned(), Value::Integer(1)),
        (
            "Inner".to_owned(),
            Value::Table(Table::from([("Flag".to_owned(), Value::Integer(2))])),
        ),
    ]))]);
    assert_eq!(
        live_dynamic_value_to_binary(&duplicate_nested, &array_nested, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Entries[]".to_owned(),
            from_type: "table".to_owned(),
            to_type: "struct".to_owned(),
        }
    );

    let empty_key = Value::Array(vec![Value::Table(Table::from([(String::new(), Value::Integer(1))]))]);
    assert_eq!(
        live_dynamic_value_to_binary(&empty_key, &array_nested, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Entries[]".to_owned(),
            from_type: "table".to_owned(),
            to_type: "struct".to_owned(),
        }
    );

    assert_eq!(
        live_dynamic_value_to_binary(&Value::Integer(5), &scalar_retyped, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Stats".to_owned(),
            from_type: "int".to_owned(),
            to_type: "struct".to_owned(),
        }
    );
    let dict_bad_key = Value::Array(vec![dictionary_row(
        Value::Integer(1),
        Value::Table(Table::from([("Score".to_owned(), Value::Integer(2))])),
    )]);
    assert_eq!(
        live_dynamic_value_to_binary(&dict_bad_key, &dict_val_narrowed, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Lookup.Key".to_owned(),
            from_type: "int".to_owned(),
            to_type: "struct".to_owned(),
        }
    );
    let dict_bad_val = Value::Array(vec![dictionary_row(
        Value::Table(Table::from([("Code".to_owned(), Value::Integer(1))])),
        null_value(),
    )]);
    assert_eq!(
        live_dynamic_value_to_binary(&dict_bad_val, &dict_val_narrowed, &field_map, owner_type_id, &empty_old, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Lookup.Value".to_owned(),
            from_type: "null".to_owned(),
            to_type: "struct".to_owned(),
        }
    );

    let list_to_int = DynamicFieldEntry {
        element_tag: DYNAMIC_TAG_I32,
        element_layout: Vec::new(),
        ..list_retyped.clone()
    };
    assert_eq!(
        live_dynamic_value_to_binary(&sample_item, &list_to_int, &field_map, owner_type_id, &old_types, None)
            .unwrap_err(),
        LiveFieldFallback {
            field: "Items".to_owned(),
            from_type: "List<struct>".to_owned(),
            to_type: "List<int>".to_owned(),
        }
    );
}
