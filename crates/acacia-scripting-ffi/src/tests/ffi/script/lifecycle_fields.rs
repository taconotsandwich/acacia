use super::support::*;

#[test]
fn attach_preserves_disabled_pending_attachment_state() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 0,
                    blob_alignment: 1,
                    fields: Vec::new(),
                    dynamic_fields: Vec::new(),
                    default_blob: Vec::new(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal disabled attachment field map"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields_with_enabled(
            "TestScript".to_string(),
            empty_authored_fields(),
            false,
        );
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(!acacia_scripting_core::managed_component::is_enabled(
                world,
                acacia_core::Entity::from(entity),
                ScriptTypeId::from(TYPE_ID)
            ));
        });
    })
    .expect("no world is bound");
}

#[test]
fn attach_seeds_fixed_defaults_before_partial_authored_overlay() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let mut default_blob = Vec::new();
        default_blob.extend_from_slice(&12.5f32.to_le_bytes());
        default_blob.extend_from_slice(&42i32.to_le_bytes());
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 8,
                    blob_alignment: 4,
                    fields: vec![
                        FieldEntry {
                            former_names: Vec::new(),
                            type_tag: 0,
                            replication: Default::default(),
                            ecs_offset: 0,
                            name: "speed".to_string(),
                        },
                        FieldEntry {
                            former_names: Vec::new(),
                            type_tag: 1,
                            replication: Default::default(),
                            ecs_offset: 4,
                            name: "health".to_string(),
                        },
                    ],
                    dynamic_fields: Vec::new(),
                    default_blob,
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields("TestScript".to_string(), authored_fields("health = 7\n"));
        scope.with_mut(|world| {
            world.register_component::<PendingScriptFields>("PendingScriptFields")
        });
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );

        let blob: [u8; 8] = scope.with_mut(|world| {
            script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID)
                .try_into()
                .unwrap()
        });
        assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 12.5);
        assert_eq!(i32::from_le_bytes(blob[4..8].try_into().unwrap()), 7);
    })
    .expect("no world is bound");
}

#[test]
fn attach_decodes_authored_fields_without_treating_them_as_a_materialized_blob() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 12,
                    blob_alignment: 4,
                    fields: vec![FieldEntry {
                        former_names: Vec::new(),
                        type_tag: 0,
                        replication: Default::default(),
                        ecs_offset: 0,
                        name: "speed".to_string(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 12],
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let authored = authored_fields("speed = 3.5\n");
        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields("TestScript".to_string(), authored);
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );

        let blob: [u8; 12] = scope.with_mut(|world| {
            script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID)
                .try_into()
                .unwrap()
        });
        assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 3.5);
    })
    .expect("no world is bound");
}

#[test]
fn attach_uses_explicit_materialized_blob_origin_verbatim() {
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
                    default_blob: 12.5f32.to_le_bytes().to_vec(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );

        let blob: [u8; 4] = scope.with_mut(|world| {
            script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID)
                .try_into()
                .unwrap()
        });
        assert_eq!(f32::from_le_bytes(blob), 3.5);
    })
    .expect("no world is bound");
}

#[test]
fn failed_materialized_attach_is_atomic_and_retry_succeeds() {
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
                    default_blob: 12.5f32.to_le_bytes().to_vec(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let entity_id = acacia_core::Entity::from(entity);
        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("TestScript".to_string(), vec![1, 2]);
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(entity_id, pending));

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InternalError
        );
        let tid = ScriptTypeId::from(TYPE_ID);
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(entity_id, tid)
            );
        });

        scope.with_mut(|world| {
            world
                .get_component_mut::<PendingScriptFields>(entity_id)
                .expect("pending fields retained after failed attach")
                .insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
        });
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ManagedScriptStore>()
                    .contains(entity_id, tid)
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn invalid_authored_fixed_fields_fail_atomically_and_can_be_retried() {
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
                        type_tag: 1,
                        replication: Default::default(),
                        ecs_offset: 0,
                        name: "count".to_string(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: 42i32.to_le_bytes().to_vec(),
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        scope.with_mut(PendingScriptFields::register);

        let tid = ScriptTypeId::from(TYPE_ID);

        let invalid_payloads = [
            vec![0xff],
            vec![0x41, 0x46, 0x54],
            authored_fields("count = 2147483648\n"),
            authored_fields("count = \"oops\"\n"),
        ];
        let mut retry_entity = None;
        for payload in invalid_payloads {
            let entity = acacia_entity_create();
            let entity_id = acacia_core::Entity::from(entity);
            let mut pending = PendingScriptFields::default();
            pending.insert_authored_fields("TestScript".to_string(), payload);
            scope.with_mut(|world| world.add_component(entity_id, pending));

            assert_eq!(
                acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
                StatusCode::InvalidArgument
            );
            scope.with_mut(|world| {
                assert!(
                    !world
                        .resource::<ManagedScriptStore>()
                        .contains(entity_id, tid)
                );
            });
            retry_entity = Some((entity, entity_id));
        }

        let (entity, entity_id) = retry_entity.expect("invalid fixture entity");
        scope.with_mut(|world| {
            world
                .get_component_mut::<PendingScriptFields>(entity_id)
                .expect("pending fields retained after failed attach")
                .insert_authored_fields("TestScript".to_string(), authored_fields("count = 7\n"));
        });
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let blob: [u8; 4] = scope.with_mut(|world| {
            script_fixed_fields(world, entity_id, TYPE_ID)
                .try_into()
                .unwrap()
        });
        assert_eq!(i32::from_le_bytes(blob), 7);
    })
    .expect("no world is bound");
}
