use super::support::*;

#[test]
fn alias_ambiguity_fails_attach_before_fixed_dynamic_or_slot_mutation() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        replication: Default::default(),
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "New.Label".into(),
        aliases: vec!["Old.Label".into()],
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let mut default_label = 7i32.to_le_bytes().to_vec();
    default_label.extend_from_slice(b"Default");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 1,
                replication: Default::default(),
                ecs_offset: 0,
                name: "New.Count".into(),
                aliases: vec!["Old.Count".into()],
            }],
            dynamic_fields: vec![label_field.clone()],
            default_blob: 42i32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "New.Label".into(),
                bytes: default_label,
            }],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    PendingScriptFields::register(&mut world);

    let entity = acacia_entity_create();
    let entity_id = acacia_core::Entity::from(entity);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored(
        "TestScript".into(),
        b"\"Old.Count\" = 7\n\"New.Label\" = \"one\"\n\"Old.Label\" = \"one\"\n".to_vec(),
    );
    world.add_component(entity_id, pending);

    let tid = ScriptTypeId::from(TYPE_ID);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InvalidArgument
    );
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .unwrap()
        .insert_authored(
            "TestScript".into(),
            b"\"Old.Count\" = 7\n\"Old.Label\" = \"renamed\"\n".to_vec(),
        );
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, entity_id, TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(i32::from_le_bytes(blob), 7);
    let stored = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(entity_id)
        .unwrap()
        .get(TYPE_ID.0, "New.Label")
        .unwrap();
    assert_eq!(
        dynamic_binary_to_toml(&stored.bytes, &label_field),
        Some(toml::Value::String("renamed".into()))
    );

    clear_world_ptr();
}

#[test]
fn attach_rejects_registered_blob_without_field_map_entry() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        register_field_blob_layout(&mut world, ScriptTypeId::from(TYPE_ID), 4, 4),
        StatusCode::Ok
    );

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn attach_rejects_field_map_default_blob_layout_mismatch() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                replication: Default::default(),
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));
    clear_world_ptr();
}

#[test]
fn attach_seeds_dynamic_defaults_with_null_distinct_from_empty() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_dynamic_label)));
    set_world_ptr(&mut world as *mut World);

    let string_field = |name: &str| DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        replication: Default::default(),
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: name.to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let list_field = |name: &str| DynamicFieldEntry {
        kind: DynamicFieldKind::List,
        replication: Default::default(),
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: name.to_string(),
        aliases: vec![],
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
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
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
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"Label = \"Override\"\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let (awake_encoding, awake_label) = AWAKE_DYNAMIC_FIELD
        .with(|cell| cell.borrow().clone())
        .expect("authored dynamic storage must be installed before Awake");
    assert_eq!(awake_encoding, DynamicFieldEncoding::Binary as u8);
    assert_eq!(
        dynamic_binary_to_toml(&awake_label, &dynamic_fields[0]),
        Some(toml::Value::String("Override".to_string()))
    );

    let fields = script_dynamic_fields(&world, acacia_core::Entity::from(entity));
    let read = |name: &str| {
        fields
            .get(TYPE_ID.0, name)
            .expect("declaration default seeded")
            .bytes
            .clone()
    };
    assert_eq!(
        dynamic_binary_to_toml(&read("Label"), &dynamic_fields[0]),
        Some(toml::Value::String("Override".to_string()))
    );
    assert_eq!(read("OptionalLabel"), (-1i32).to_le_bytes());
    assert_eq!(
        dynamic_binary_to_toml(&read("Scores"), &dynamic_fields[2]),
        Some(toml::Value::Array(vec![
            toml::Value::Integer(3),
            toml::Value::Integer(5),
        ]))
    );
    assert_eq!(read("OptionalScores"), (-1i32).to_le_bytes());

    clear_world_ptr();
}

#[test]
fn attach_seeds_fixed_default_without_seeding_absent_dynamic_defaults() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                replication: Default::default(),
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![
                DynamicFieldEntry {
                    kind: DynamicFieldKind::Dictionary,
                    replication: Default::default(),
                    element_tag: 0,
                    key_tag: DYNAMIC_TAG_STRING,
                    value_tag: DYNAMIC_TAG_I32,
                    name: "Lookup".to_string(),
                    aliases: vec![],
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    kind: DynamicFieldKind::Scalar,
                    replication: Default::default(),
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_CHAR,
                    name: "Letter".to_string(),
                    aliases: vec![],
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
            ],
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob), 12.5);

    let dynamic = script_dynamic_fields(&world, acacia_core::Entity::from(entity));
    assert!(
        dynamic.get(TYPE_ID.0, "Lookup").is_none(),
        "un-authored dictionary remains absent from native dynamic storage"
    );
    assert!(
        dynamic.get(TYPE_ID.0, "Letter").is_none(),
        "un-authored scalar remains absent from native dynamic storage"
    );

    clear_world_ptr();
}
