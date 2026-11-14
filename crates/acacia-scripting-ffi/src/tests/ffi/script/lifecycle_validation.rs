use super::support::*;

#[test]
fn attach_rejects_registered_blob_without_field_map_entry() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                register_field_blob_layout(world, ScriptTypeId::from(TYPE_ID), 4, 4),
                StatusCode::Ok
            );
        });

        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InternalError
        );
        scope.with_mut(|world| {
            assert!(!world.resource::<ManagedScriptStore>().contains(
                acacia_core::Entity::from(entity),
                ScriptTypeId::from(TYPE_ID)
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn attach_rejects_field_map_default_blob_layout_mismatch() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 4,
                    blob_alignment: 4,
                    fields: vec![FieldEntry {
                        former_names: Vec::new(),
                        type_tag: 0,
                        replication: Default::default(),
                        ecs_offset: 0,
                        name: "speed".to_string(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: Vec::new(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InternalError
        );
        scope.with_mut(|world| {
            assert!(!world.resource::<ManagedScriptStore>().contains(
                acacia_core::Entity::from(entity),
                ScriptTypeId::from(TYPE_ID)
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn attach_seeds_dynamic_defaults_with_null_distinct_from_empty() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_dynamic_label)));
    enter_world(&mut world, |scope| {
        let string_field = |name: &str| DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: Default::default(),
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: name.to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let list_field = |name: &str| DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::List,
            replication: Default::default(),
            element_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            name: name.to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let dynamic_fields = vec![
            string_field("Label"),
            string_field("OptionalLabel"),
            list_field("Scores"),
            list_field("OptionalScores"),
        ];
        let mut scores = 2i32.to_le_bytes().to_vec();
        scores.extend_from_slice(&3i32.to_le_bytes());
        scores.extend_from_slice(&5i32.to_le_bytes());
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 0,
                    blob_alignment: 1,
                    fields: Vec::new(),
                    dynamic_fields: dynamic_fields.clone(),
                    default_blob: Vec::new(),
                    dynamic_defaults: vec![
                        DynamicFieldDefault {
                            name: "Label".to_string(),
                            bytes: 0i32.to_le_bytes().to_vec(),
                        },
                        DynamicFieldDefault {
                            name: "OptionalLabel".to_string(),
                            bytes: (-1i32).to_le_bytes().to_vec(),
                        },
                        DynamicFieldDefault {
                            name: "Scores".to_string(),
                            bytes: scores,
                        },
                        DynamicFieldDefault {
                            name: "OptionalScores".to_string(),
                            bytes: (-1i32).to_le_bytes().to_vec(),
                        },
                    ],
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields(
            "TestScript".to_string(),
            authored_fields("Label = \"Override\"\n"),
        );
        scope.with_mut(|world| {
            world.register_component::<PendingScriptFields>("PendingScriptFields")
        });
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );

        let (awake_encoding, awake_label) = AWAKE_DYNAMIC_FIELD
            .with(|cell| cell.borrow().clone())
            .expect("authored dynamic storage must be installed before Awake");
        assert_eq!(awake_encoding, DynamicFieldEncoding::Binary as u8);
        assert_eq!(
            dynamic_binary_to_value(&awake_label, &dynamic_fields[0]),
            Some(acacia_binary::Value::String("Override".to_string()))
        );

        scope.with_mut(|world| {
            let fields = script_dynamic_fields(world, acacia_core::Entity::from(entity));
            let read = |name: &str| {
                fields
                    .get(TYPE_ID.0, name)
                    .expect("declaration default seeded")
                    .bytes
                    .clone()
            };
            assert_eq!(
                dynamic_binary_to_value(&read("Label"), &dynamic_fields[0]),
                Some(acacia_binary::Value::String("Override".to_string()))
            );
            assert_eq!(read("OptionalLabel"), (-1i32).to_le_bytes());
            assert_eq!(
                dynamic_binary_to_value(&read("Scores"), &dynamic_fields[2]),
                Some(acacia_binary::Value::Array(vec![
                    acacia_binary::Value::Integer(3),
                    acacia_binary::Value::Integer(5),
                ]))
            );
            assert_eq!(read("OptionalScores"), (-1i32).to_le_bytes());
        });
    })
    .expect("no world is bound");
}

#[test]
fn attach_seeds_fixed_default_without_seeding_absent_dynamic_defaults() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 4,
                    blob_alignment: 4,
                    fields: vec![FieldEntry {
                        former_names: Vec::new(),
                        type_tag: 0,
                        replication: Default::default(),
                        ecs_offset: 0,
                        name: "speed".to_string(),
                    }],
                    dynamic_fields: vec![
                        DynamicFieldEntry {
                            former_names: Vec::new(),
                            kind: DynamicFieldKind::Dictionary,
                            replication: Default::default(),
                            element_tag: 0,
                            key_tag: DYNAMIC_TAG_STRING,
                            value_tag: DYNAMIC_TAG_I32,
                            name: "Lookup".to_string(),
                            element_layout: Vec::new(),
                            key_layout: Vec::new(),
                            value_layout: Vec::new(),
                        },
                        DynamicFieldEntry {
                            former_names: Vec::new(),
                            kind: DynamicFieldKind::Scalar,
                            replication: Default::default(),
                            element_tag: 0,
                            key_tag: 0,
                            value_tag: DYNAMIC_TAG_CHAR,
                            name: "Letter".to_string(),
                            element_layout: Vec::new(),
                            key_layout: Vec::new(),
                            value_layout: Vec::new(),
                        },
                    ],
                    default_blob: 12.5f32.to_le_bytes().to_vec(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let blob: [u8; 4] = scope.with_mut(|world| {
            script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID)
                .try_into()
                .unwrap()
        });
        assert_eq!(f32::from_le_bytes(blob), 12.5);

        scope.with_mut(|world| {
            let dynamic = script_dynamic_fields(world, acacia_core::Entity::from(entity));
            assert!(
                dynamic.get(TYPE_ID.0, "Lookup").is_none(),
                "un-authored dictionary remains absent from native dynamic storage"
            );
            assert!(
                dynamic.get(TYPE_ID.0, "Letter").is_none(),
                "un-authored scalar remains absent from native dynamic storage"
            );
        });
    })
    .expect("no world is bound");
}
