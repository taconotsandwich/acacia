use super::support::*;

#[test]
fn clone_neutralizes_slot_and_stages_pending_fields() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));

        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(acacia_core::Entity::from(source), None)
                .expect("clone succeeds")
        });

        // Source keeps its own live managed handle.
        scope.with_mut(|world| {
            assert_eq!(
                slot_gc_handle(world, acacia_core::Entity::from(source)),
                GC_HANDLE.0,
                "source retains its managed instance"
            );
        });

        scope.with_mut(|world| assert_eq!(slot_gc_handle(world, clone), 0));
        scope.with_mut(|world| {
            assert!(acacia_scripting_core::managed_component::is_enabled(
                world,
                clone,
                TYPE_ID.into()
            ));
        });

        // Instead it carries a pending-attach entry holding the exact field bytes, so
        // the runtime attach pass will give it a fresh managed shell with equal data.
        scope.with_mut(|world| {
            let pending = world
                .get_component::<PendingScriptFields>(clone)
                .expect("clone staged for a fresh managed shell");
            let blob = pending
                .scripts
                .get("TestScript")
                .expect("pending entry for the cloned script");
            assert_eq!(blob.len(), 4, "raw fixed-field blob is staged verbatim");
            assert_eq!(f32::from_le_bytes(blob[..].try_into().unwrap()), 3.5);
        });

        assert_eq!(
            acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xCAFE)),
            StatusCode::Ok
        );
        let attached_blob: [u8; 4] =
            scope.with_mut(|world| script_fixed_fields(world, clone, TYPE_ID).try_into().unwrap());
        assert_eq!(
            f32::from_le_bytes(attached_blob),
            3.5,
            "reattaching a clone preserves its exact blob instead of reapplying defaults"
        );
    })
    .expect("no world is bound");
}

#[test]
fn despawning_clone_source_tears_down_source_only() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "1.0"));
        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(acacia_core::Entity::from(source), None)
                .expect("clone succeeds")
        });
        reset_lifecycle_counts();

        // Despawning the source tears down ONLY the source's live instance; the clone
        // shares no managed handle, so it is untouched and stays alive.
        assert_eq!(acacia_entity_destroy(source), StatusCode::Ok);
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "teardown fires once, for the source's live instance only"
        );
        scope.with_mut(|world| assert!(world.is_alive(clone), "clone survives source despawn"));
        scope.with_mut(|world| {
            assert!(
                world.get_component::<PendingScriptFields>(clone).is_some(),
                "clone still awaits its fresh managed shell"
            );
        });

        // Despawning the clone fires no further teardown: it never held a live handle,
        // so there is nothing to double-free.
        scope.with_mut(|world| assert!(world.despawn(clone)));
        assert_eq!(
            DESTROY_COUNT.with(|c| c.get()),
            1,
            "clone holds no managed handle -- no second OnDestroy"
        );
    })
    .expect("no world is bound");
}

#[test]
fn clone_field_values_are_independent_of_later_source_mutation() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));

        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(acacia_core::Entity::from(source), None)
                .expect("clone succeeds")
        });

        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedScriptStore>()
                .fixed_fields_mut(acacia_core::Entity::from(source), ScriptTypeId::from(TYPE_ID))
                .expect("source managed script")
                .copy_from_slice(&9.0f32.to_le_bytes());
        });

        // The clone's staged fields captured the value at clone time and are unaffected.
        scope.with_mut(|world| {
            let pending = world.get_component::<PendingScriptFields>(clone).expect("clone staged");
            let blob = pending.scripts.get("TestScript").expect("pending entry");
            assert_eq!(
                f32::from_le_bytes(blob[..].try_into().unwrap()),
                3.5,
                "clone field data is an independent snapshot, not aliased to the source"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn disabled_script_clone_replaces_colliding_pending_and_preserves_unrelated() {
    let canonical_name = "Game.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        scope.with_mut(PendingScriptFields::register);
        assert_eq!(
            register_type_with_metadata(TYPE_ID, canonical_name, TEST_LAYOUT_FINGERPRINT),
            StatusCode::Ok
        );

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "2.0"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, source, TYPE_ID));
        assert_eq!(
            acacia_script_set_enabled(source, TYPE_ID, identity, FfiBool::FALSE),
            StatusCode::Ok
        );
        let source_entity = acacia_core::Entity::from(source);
        let mut lingering = PendingScriptFields::default();
        lingering.insert_materialized(canonical_name.to_string(), 0.5f32.to_le_bytes().to_vec());
        lingering.insert_materialized("TestScript".to_string(), 1.0f32.to_le_bytes().to_vec());
        let other_payload = authored_fields("hp = 10\n");
        lingering.insert_authored_fields("OtherScript".to_string(), other_payload.clone());
        scope.with_mut(|world| world.add_component(source_entity, lingering));

        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(source_entity, None)
                .expect("clone succeeds")
        });

        scope.with_mut(|world| {
            let store = world.resource::<ManagedScriptStore>();
            let cloned_entry = store
                .get(clone, ScriptTypeId::from(TYPE_ID))
                .expect("disabled clone keeps neutralized storage");
            assert_eq!(cloned_entry.slot().gc_handle, 0);
            {
                assert!(!acacia_scripting_core::managed_component::is_enabled(
                    world,
                    clone,
                    ScriptTypeId::from(TYPE_ID)
                ));
            };
            assert_eq!(cloned_entry.fixed_fields(), 2.0f32.to_le_bytes());
        });
        scope.with_mut(|world| {
            let clone_pending = world
                .get_component::<PendingScriptFields>(clone)
                .expect("clone retains its reshell intent and unrelated pending script");
            assert_eq!(
                clone_pending.scripts.get("OtherScript").map(Vec::as_slice),
                Some(other_payload.as_slice())
            );
            assert_eq!(
                clone_pending.scripts.get(canonical_name).map(Vec::as_slice),
                Some(2.0f32.to_le_bytes().as_slice())
            );
            assert_eq!(clone_pending.is_enabled(canonical_name), Some(false));
            assert!(!clone_pending.scripts.contains_key("TestScript"));
        });

        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ManagedScriptStore>()
                    .contains(source_entity, ScriptTypeId::from(TYPE_ID))
            );
        });
        scope.with_mut(|world| {
            let source_pending = world
                .get_component::<PendingScriptFields>(source_entity)
                .expect("source pending scripts remain unchanged");
            assert!(source_pending.scripts.contains_key(canonical_name));
            assert!(source_pending.scripts.contains_key("TestScript"));
            assert!(source_pending.scripts.contains_key("OtherScript"));
        });
    })
    .expect("no world is bound");
}

#[test]
fn clone_during_registration_gap_preserves_store_state_and_pending_script() {
    let pending_name = "Game.Pending.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    PendingScriptFields::register(&mut world);
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let source_entity = acacia_core::Entity::from(source);
        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedScriptStore>()
                .dynamic_fields_mut(source_entity)
                .expect("source dynamic storage")
                .set(
                    TYPE_ID.0,
                    "label".to_string(),
                    acacia_script_fields::DynamicFieldValue::binary(b"source-label".to_vec()),
                );
        });
        let mut pending = PendingScriptFields::default();
        let pending_payload = authored_fields("speed = 1.0\n");
        let other_payload = authored_fields("value = 7\n");
        pending.insert_authored_fields(pending_name.to_string(), pending_payload.clone());
        pending.insert_authored_fields("Other.Script".to_string(), other_payload.clone());
        scope.with_mut(|world| world.add_component(source_entity, pending));
        scope.with_mut(|world| world.remove_resource::<ScriptTypeMap>());

        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(source_entity, None)
                .expect("clone succeeds during the registration gap")
        });

        scope.with_mut(|world| {
            let store = world.resource::<ManagedScriptStore>();
            assert!(store.contains(source_entity, ScriptTypeId::from(TYPE_ID)));
            let cloned_entry = store
                .get(clone, ScriptTypeId::from(TYPE_ID))
                .expect("clone keeps neutralized managed storage");
            assert_eq!(cloned_entry.slot().gc_handle, 0);
            assert_eq!(cloned_entry.fixed_fields(), 3.5f32.to_le_bytes());
            assert_eq!(
                store
                    .dynamic_fields(clone)
                    .and_then(|fields| fields.get(TYPE_ID.0, "label"))
                    .map(|value| value.bytes.as_slice()),
                Some(b"source-label".as_slice())
            );
        });
        scope.with_mut(|world| {
            let clone_pending = world
                .get_component::<PendingScriptFields>(clone)
                .expect("pending scripts survive the registration gap");
            assert_eq!(
                clone_pending.scripts.get(pending_name).map(Vec::as_slice),
                Some(pending_payload.as_slice())
            );
            assert_eq!(
                clone_pending.scripts.get("Other.Script").map(Vec::as_slice),
                Some(other_payload.as_slice())
            );
        });

        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        assert_eq!(
            acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xcafe)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let adopted = script_entry(world, clone, TYPE_ID);
            assert_eq!(adopted.slot().gc_handle, 0xcafe);
            assert_eq!(adopted.fixed_fields(), 3.5f32.to_le_bytes());
        });
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<ManagedScriptStore>()
                    .dynamic_fields(clone)
                    .and_then(|fields| fields.get(TYPE_ID.0, "label"))
                    .map(|value| value.bytes.as_slice()),
                Some(b"source-label".as_slice())
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn clone_with_missing_script_type_map_preserves_neutralized_storage() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(ManagedScriptStore::new());
    PendingScriptFields::register(&mut world);
    let source = world.spawn();
    let removed_type_name = "MissingMap.Script";
    let script_type_id = ScriptTypeId::from_raw_unchecked(xxhash_rust::xxh64::xxh64(removed_type_name.as_bytes(), 0));
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            source,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(0xbeef), FfiEntity::from(source).0, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, source, script_type_id, true);
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized(removed_type_name.to_string(), Vec::new());
    let other_payload = authored_fields("value = 9\n");
    pending.insert_authored_fields("Other.Script".to_string(), other_payload.clone());
    world.add_component(source, pending);

    let clone = world
        .clone_entity_recursive(source, None)
        .expect("clone succeeds without script type metadata");

    let store = world.resource::<ManagedScriptStore>();
    let cloned_entry = store
        .get(clone, script_type_id)
        .expect("neutralized storage survives without a type map");
    assert_eq!(cloned_entry.slot().gc_handle, 0);
    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("pending scripts survive without a type map");
    assert!(clone_pending.scripts.contains_key(removed_type_name));
    assert_eq!(
        clone_pending.scripts.get("Other.Script").map(Vec::as_slice),
        Some(other_payload.as_slice())
    );
}

#[test]
fn clone_reshell_replaces_pending_fields_authored_under_the_type_id_name() {
    // A pending entry keyed by a name that hashes to the script's type id is that
    // script, even when the type now goes by another name and no field map knows
    // the id. The reshell must replace it, or the clone stages one script twice.
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(ManagedScriptStore::new());
    PendingScriptFields::register(&mut world);
    let authored_name = "Legacy.Script";
    let script_type_id = ScriptTypeId::from_raw_unchecked(xxhash_rust::xxh64::xxh64(authored_name.as_bytes(), 0));
    let mut types = ScriptTypeMap::new();
    types.register(
        script_type_id,
        "Game.Renamed".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        CallbackMask::NONE,
    );
    world.insert_resource(types);
    let source = world.spawn();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            source,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(0xbeef), FfiEntity::from(source).0, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, source, script_type_id, true);
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized(authored_name.to_string(), vec![1, 2]);
    world.add_component(source, pending);

    let clone = world.clone_entity_recursive(source, None).expect("clone succeeds");

    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged for reattach");
    let staged: Vec<&str> = clone_pending.scripts.keys().map(String::as_str).collect();
    assert_eq!(staged, ["Game.Renamed"]);
}
