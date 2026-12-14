use acacia_scripting_core::script_packet::DispatchFixedBlob;

use super::support::*;

#[test]
fn attach_fires_awake_then_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::Ok);

        let (expected_attachment_identity, expected_slot) = scope.with_mut(|world| {
            let entry = script_entry(world, acacia_core::Entity::from(entity), TYPE_ID);
            (
                entry.attachment_identity(),
                DispatchFixedBlob::from(entry.fixed_fields_slot()),
            )
        });
        assert_ne!(expected_slot.generation, 0);
        BIND_ATTACHMENTS.with(|entries| {
            assert_eq!(
                entries.borrow().as_slice(),
                [DispatchAttachmentEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: entity.0,
                    script_type_id: TYPE_ID.0,
                    attachment_identity: expected_attachment_identity,
                    enabled: 1,
                    fixed_blob: expected_slot,
                }]
            );
        });
        CALLBACK_ORDER.with(|order| {
            assert_eq!(order.borrow().as_slice(), ["bind", "awake", "enable"]);
        });

        assert_eq!(AWAKE_COUNT.with(|c| c.get()), 1, "on_awake must fire once on attach");
        assert_eq!(ENABLE_COUNT.with(|c| c.get()), 1, "on_enable must fire once on attach");
        assert_eq!(DISABLE_COUNT.with(|c| c.get()), 0, "on_disable must not fire on attach");
        assert_eq!(DESTROY_COUNT.with(|c| c.get()), 0, "on_destroy must not fire on attach");
    })
    .expect("no world is bound");
}

#[test]
fn callback_free_attach_binds_identity_and_synchronizes_lifecycle_state() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(
            register_default_type_with_callback_mask(TYPE_ID, CallbackMask::NONE.0),
            StatusCode::Ok
        );
        let entity = acacia_entity_create();
        assert_eq!(acacia_script_attach(entity, TYPE_ID, GC_HANDLE), StatusCode::Ok);

        let (attachment_identity, expected_slot) = scope.with_mut(|world| {
            let entry = script_entry(world, acacia_core::Entity::from(entity), TYPE_ID);
            (
                entry.attachment_identity(),
                DispatchFixedBlob::from(entry.fixed_fields_slot()),
            )
        });
        BIND_ATTACHMENTS.with(|entries| {
            assert_eq!(
                entries.borrow().as_slice(),
                [DispatchAttachmentEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: entity.0,
                    script_type_id: TYPE_ID.0,
                    attachment_identity,
                    enabled: 1,
                    fixed_blob: expected_slot,
                }]
            );
        });
        CALLBACK_ORDER.with(|order| assert_eq!(order.borrow().as_slice(), ["bind", "enable"]));
        assert_eq!(AWAKE_COUNT.with(Cell::get), 0);
        assert_eq!(ENABLE_COUNT.with(Cell::get), 1);
    })
    .expect("no world is bound");
}

#[test]
fn disabled_neutralized_adoption_does_not_dispatch_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            if world.get_resource::<ManagedScriptStore>().is_none() {
                world.insert_resource(ManagedScriptStore::new());
            }
        });
        let slot = ScriptSlot::new(GCHandle(0), entity.0, CallbackMask::ALL);
        let placeholder = ManagedScriptEntry::new(slot, Vec::new());
        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(native_entity, ScriptTypeId::from(TYPE_ID), placeholder, 0)
                .expect("disabled placeholder insertion");
        });
        scope.with_mut(|world| {
            acacia_scripting_core::managed_component::attach(world, native_entity, ScriptTypeId::from(TYPE_ID), false);
        });

        assert_eq!(acacia_script_attach(entity, TYPE_ID, GC_HANDLE), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(!acacia_scripting_core::managed_component::is_enabled(
                world,
                native_entity,
                ScriptTypeId::from(TYPE_ID)
            ));
        });
        let (attachment_identity, expected_slot) = scope.with_mut(|world| {
            let entry = script_entry(world, native_entity, TYPE_ID);
            (
                entry.attachment_identity(),
                DispatchFixedBlob::from(entry.fixed_fields_slot()),
            )
        });
        BIND_ATTACHMENTS.with(|entries| {
            assert_eq!(
                entries.borrow().as_slice(),
                [DispatchAttachmentEntry {
                    gc_handle: GC_HANDLE.0,
                    entity_bits: entity.0,
                    script_type_id: TYPE_ID.0,
                    attachment_identity,
                    enabled: 0,
                    fixed_blob: expected_slot,
                }]
            );
        });
        assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
        CALLBACK_ORDER.with(|order| assert_eq!(order.borrow().as_slice(), ["bind", "awake"]));
    })
    .expect("no world is bound");
}

#[test]
fn attach_installs_authored_ecs_blob_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_blob)));
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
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
                    default_blob: vec![0; 4],
                    dynamic_defaults: Vec::new(),
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });

        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields("TestScript".to_string(), authored_fields("speed = 3.5\n"));
        scope.with_mut(|world| world.register_component::<PendingScriptFields>("PendingScriptFields"));
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));

        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::Ok);

        CALLBACK_ORDER.with(|order| {
            assert_eq!(
                order.borrow().as_slice(),
                ["bind", "awake", "enable"],
                "attachment binding, Awake, and OnEnable must retain protocol order"
            );
        });
        assert_eq!(
            AWAKE_BLOB_BITS.with(|cell| cell.get()),
            Some(3.5f32.to_bits()),
            "authored fixed storage must be installed before Awake"
        );

        let blob = scope.with_mut(|world| script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID));
        assert_eq!(blob.len(), 4);
        assert_eq!(f32::from_le_bytes(blob.try_into().unwrap()), 3.5);
    })
    .expect("no world is bound");
}

#[test]
fn attach_to_world_installs_native_defaults_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_native_defaults)));
    enter_world(&mut world, |scope| {
        let label_field = DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: Default::default(),
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Label".to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let mut label_default = 5i32.to_le_bytes().to_vec();
        label_default.extend_from_slice(b"Ready");
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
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
                    dynamic_fields: vec![label_field.clone()],
                    default_blob: 12.5f32.to_le_bytes().to_vec(),
                    dynamic_defaults: vec![DynamicFieldDefault {
                        name: "Label".to_string(),
                        bytes: label_default,
                    }],
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });

        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = acacia_entity_create();
        let status = scope.with_mut(|world| acacia_script_attach_to_world(world, entity, TYPE_ID, GC_HANDLE));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            AWAKE_BLOB_BITS.with(|cell| cell.get()),
            Some(12.5f32.to_bits()),
            "fixed declaration defaults must be installed before Awake"
        );
        let (encoding, bytes) = AWAKE_DYNAMIC_FIELD
            .with(|cell| cell.borrow().clone())
            .expect("dynamic declaration defaults must be installed before Awake");
        assert_eq!(encoding, DynamicFieldEncoding::Binary as u8);
        assert_eq!(
            dynamic_binary_to_value(&bytes, &label_field),
            Some(acacia_binary::Value::String("Ready".to_string()))
        );
    })
    .expect("no world is bound");
}

#[test]
fn attach_hydrates_pending_dynamic_fields() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let label_field = DynamicFieldEntry {
            former_names: Vec::new(),
            kind: DynamicFieldKind::Scalar,
            replication: Default::default(),
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            name: "label".to_string(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let mut label_default = 7i32.to_le_bytes().to_vec();
        label_default.extend_from_slice(b"Default");
        scope.with_mut(|world| {
            world.insert_resource(FieldMapResource::from_entries(vec![
                acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
                    type_id: TYPE_ID.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    blob_size: 0,
                    blob_alignment: 1,
                    fields: Vec::new(),
                    dynamic_fields: vec![label_field.clone()],
                    default_blob: Vec::new(),
                    dynamic_defaults: vec![DynamicFieldDefault {
                        name: "label".to_string(),
                        bytes: label_default,
                    }],
                })
                .expect("seal canonical v1 field-map fixture"),
            ]));
        });

        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields("TestScript".to_string(), authored_fields("label = \"Spawned\"\n"));
        scope.with_mut(|world| world.register_component::<PendingScriptFields>("PendingScriptFields"));
        scope.with_mut(|world| world.add_component(acacia_core::Entity::from(entity), pending));

        let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let dynamic = script_dynamic_fields(world, acacia_core::Entity::from(entity));
            let value = dynamic
                .get(TYPE_ID.0, "label")
                .expect("pending authored fields should hydrate the dynamic field");
            assert_eq!(value.encoding, DynamicFieldEncoding::Binary);
            assert_eq!(
                dynamic_binary_to_value(&value.bytes, &label_field),
                Some(acacia_binary::Value::String("Spawned".to_string()))
            );
        });
    })
    .expect("no world is bound");
}
