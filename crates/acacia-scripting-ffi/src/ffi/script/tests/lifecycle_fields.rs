use super::support::*;

#[test]
fn attach_preserves_disabled_pending_attachment_state() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal disabled attachment field map"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_with_enabled("TestScript".to_string(), Vec::new(), false);
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(
        !script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID)
            .slot()
            .is_enabled()
    );

    clear_world_ptr();
}

#[test]
fn attach_seeds_fixed_defaults_before_partial_toml_overlay() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let mut default_blob = Vec::new();
    default_blob.extend_from_slice(&12.5f32.to_le_bytes());
    default_blob.extend_from_slice(&42i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size: 8,
            blob_alignment: 4,
            fields: vec![
                FieldEntry {
                    type_tag: 0,
                    replication: Default::default(),
                    ecs_offset: 0,
                    name: "speed".to_string(),
                    aliases: vec![],
                },
                FieldEntry {
                    type_tag: 1,
                    replication: Default::default(),
                    ecs_offset: 4,
                    name: "health".to_string(),
                    aliases: vec![],
                },
            ],
            dynamic_fields: Vec::new(),
            default_blob,
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"health = 7\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 8] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 12.5);
    assert_eq!(i32::from_le_bytes(blob[4..8].try_into().unwrap()), 7);

    clear_world_ptr();
}

#[test]
fn attach_parses_authored_toml_even_when_its_length_matches_blob_size() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
            blob_size: 12,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                replication: Default::default(),
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 12],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let authored = b"speed = 3.5\n".to_vec();
    assert_eq!(authored.len(), 12);
    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored("TestScript".to_string(), authored);
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 12] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn attach_uses_explicit_materialized_blob_origin_verbatim() {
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
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 4] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob), 3.5);

    clear_world_ptr();
}

#[test]
fn failed_materialized_attach_is_atomic_and_retry_succeeds() {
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
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let entity_id = acacia_core::Entity::from(entity);
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("TestScript".to_string(), vec![1, 2]);
    PendingScriptFields::register(&mut world);
    world.add_component(entity_id, pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    let tid = ScriptTypeId::from(TYPE_ID);
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .expect("pending fields retained after failed attach")
        .insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    clear_world_ptr();
}

#[test]
fn invalid_authored_fixed_fields_fail_atomically_and_can_be_retried() {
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
                type_tag: 1,
                replication: Default::default(),
                ecs_offset: 0,
                name: "count".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 42i32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    PendingScriptFields::register(&mut world);

    let tid = ScriptTypeId::from(TYPE_ID);

    let invalid_payloads = [
        vec![0xff],
        b"count = [".to_vec(),
        b"count = 2147483648\n".to_vec(),
        b"count = \"oops\"\n".to_vec(),
    ];
    let mut retry_entity = None;
    for payload in invalid_payloads {
        let entity = acacia_entity_create();
        let entity_id = acacia_core::Entity::from(entity);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored("TestScript".to_string(), payload);
        world.add_component(entity_id, pending);

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InvalidArgument
        );
        assert!(!world
            .resource::<ManagedScriptStore>()
            .contains(entity_id, tid));
        retry_entity = Some((entity, entity_id));
    }

    let (entity, entity_id) = retry_entity.expect("invalid fixture entity");
    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .expect("pending fields retained after failed attach")
        .insert_authored("TestScript".to_string(), b"count = 7\n".to_vec());
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, entity_id, TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(i32::from_le_bytes(blob), 7);

    clear_world_ptr();
}
