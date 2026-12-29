use acacia_script_fields::DynamicFieldValue;

use super::support::*;

#[test]
fn registration_set_commit_replaces_removed_types_and_accepts_empty_set() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let first_name = "Game.FirstScript";
        let first = fixed_i32_field_map_entry(first_name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&first), &[first_name]),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ScriptTypeMap>()
                    .get(ScriptTypeId::from_raw_unchecked(first.type_id))
                    .is_some()
            );
        });

        let second_name = "Game.SecondScript";
        let second = fixed_i32_field_map_entry(second_name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&second), &[second_name]),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(
                script_types
                    .get(ScriptTypeId::from_raw_unchecked(first.type_id))
                    .is_none()
            );
            assert!(
                script_types
                    .get(ScriptTypeId::from_raw_unchecked(second.type_id))
                    .is_some()
            );
        });
        scope.with_mut(|world| {
            let field_map = world.resource::<FieldMapResource>();
            assert!(field_map.get_by_id(first.type_id).is_none());
            assert!(field_map.get_by_id(second.type_id).is_some());
        });

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(world.resource::<ScriptTypeMap>().registration_snapshot().is_empty());
        });
        scope.with_mut(|world| {
            assert!(world.resource::<FieldMapResource>().get_by_id(second.type_id).is_none());
        });
    })
    .expect("no world is bound");
}

/// Registers a type with the field `Value`, and gives a new entity storage of
/// that type with a `Value` of 9.
fn stored_script(scope: &mut WorldScope, name: &str) -> (FieldBlobEntry, acacia_core::Entity) {
    let entry = fixed_i32_field_map_entry(name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
        StatusCode::Ok
    );
    let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
    let entity = scope.with_mut(|world| {
        PendingScriptFields::register(world);
        let entity = insert_registration_test_script(world, type_id, 0);
        world
            .resource_mut::<ManagedScriptStore>()
            .fixed_fields_mut(entity, type_id)
            .expect("the script has storage")
            .copy_from_slice(&9i32.to_le_bytes());
        entity
    });
    (entry, entity)
}

/// `name` waits on `entity` with its fields by name, and nothing is left of
/// the storage it had.
fn assert_waits_by_field_name(world: &World, entity: acacia_core::Entity, name: &str, entry: &FieldBlobEntry) {
    let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
    let marker = acacia_scripting_core::managed_component::component_id(world, type_id).expect("the script's marker");
    assert!(!world.resource::<ManagedScriptStore>().contains(entity, type_id));
    assert!(!world.has_component_by_id(entity, marker));
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("the script waits");
    assert_eq!(pending.scripts[name], authored_fields("Value = 9"));
    assert!(pending.holds_live_fields(name));
    assert_eq!(pending.is_enabled(name), Some(false));
}

#[test]
fn a_removed_type_leaves_its_scripts_waiting_with_their_fields_by_name() {
    type StoreRecord = fn(&mut PendingScriptFields, &str);
    let records: [StoreRecord; 2] = [
        |pending, name| {
            pending.insert_existing_native(name.to_owned());
            pending.set_enabled(name, false);
        },
        |pending, name| pending.insert_materialized_with_enabled(name.to_owned(), 9i32.to_le_bytes().to_vec(), false),
    ];
    for record in records {
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let name = "Game.RemovedNeutralizedScript";
            let (entry, entity) = stored_script(scope, name);
            let retained_name = "Game.RetainedPendingScript";
            let retained_payload = authored_fields("value = 7");
            let mut pending = PendingScriptFields::default();
            record(&mut pending, name);
            pending.insert_authored_fields(retained_name.to_owned(), retained_payload.clone());
            scope.with_mut(|world| world.add_component(entity, pending));

            assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);

            scope.with_mut(|world| {
                let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
                assert!(!world.resource::<ScriptTypeMap>().is_registered(type_id));
                assert!(world.resource::<FieldMapResource>().get_by_id(entry.type_id).is_none());
                assert_waits_by_field_name(world, entity, name, &entry);
                let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
                assert_eq!(pending.scripts[retained_name], retained_payload);
                assert!(!pending.holds_live_fields(retained_name));
            });
        })
        .expect("no world is bound");
    }
}

/// Commits a set in which the assembly declares the type `name` and its
/// metadata lacks it.
fn quarantine(name: &str, entry: &FieldBlobEntry) {
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(
        register_type_with_metadata(FfiScriptTypeId(entry.type_id), name, entry.layout_fingerprint),
        StatusCode::Ok
    );
    let path = write_field_map(&[], &[]);
    assert_eq!(call_field_map_load(&path), StatusCode::Ok);
    remove_field_map_pair(&path);
}

#[test]
fn a_live_script_of_a_quarantined_type_runs_on() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.QuarantinedLiveScript";
        let entry = fixed_i32_field_map_entry(name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
            StatusCode::Ok
        );
        let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
        let entity = scope.with_mut(|world| insert_registration_test_script(world, type_id, 77));

        quarantine(name, &entry);

        scope.with_mut(|world| {
            assert!(world.resource::<ScriptQuarantine>().reason(name).is_some());
            let store = world.resource::<ManagedScriptStore>();
            let script = store.get(entity, type_id).expect("the script is still attached");
            assert_eq!(script.slot().gc_handle, 77);
            assert_eq!(script.fixed_fields().len(), 4);
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_quarantined_type_leaves_its_scripts_waiting_with_their_fields_by_name() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.QuarantinedNeutralizedScript";
        let (entry, entity) = stored_script(scope, name);
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native(name.to_owned());
        pending.set_enabled(name, false);
        scope.with_mut(|world| world.add_component(entity, pending));

        quarantine(name, &entry);

        scope.with_mut(|world| {
            assert!(world.resource::<ScriptQuarantine>().reason(name).is_some());
            assert_waits_by_field_name(world, entity, name, &entry);
        });
    })
    .expect("no world is bound");
}

#[test]
fn storage_nothing_waits_for_goes_with_its_type() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.AuthoredNeutralizedScript";
        let (entry, entity) = stored_script(scope, name);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields(name.to_owned(), authored_fields("Value = 3"));
        scope.with_mut(|world| world.add_component(entity, pending));

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);

        scope.with_mut(|world| {
            let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
            assert!(!world.resource::<ManagedScriptStore>().contains(entity, type_id));
            let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
            assert_eq!(pending.scripts[name], authored_fields("Value = 3"));
            assert!(!pending.holds_live_fields(name));
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_type_whose_scripts_cannot_be_read_is_not_removed() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.UnreadableNeutralizedScript";
        let (entry, entity) = stored_script(scope, name);
        let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native(name.to_owned());
        scope.with_mut(|world| {
            world.add_component(entity, pending);
            world
                .resource_mut::<ManagedScriptStore>()
                .dynamic_fields_mut(entity)
                .expect("the script has dynamic storage")
                .set(entry.type_id, "Unknown".to_owned(), DynamicFieldValue::binary(vec![1]));
        });

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::InvalidArgument);

        let error = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(error.contains(name) && error.contains("Unknown"), "{error}");
        scope.with_mut(|world| {
            assert!(world.resource::<ScriptTypeMap>().is_registered(type_id));
            assert!(!world.resource::<ScriptTypeMap>().registration_set_active());
            assert!(world.resource::<ManagedScriptStore>().contains(entity, type_id));
        });
    })
    .expect("no world is bound");
}

#[test]
fn registration_set_rejects_live_type_removal_without_partial_cleanup() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.LiveReloadScript";
        let entry = fixed_i32_field_map_entry(name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
            StatusCode::Ok
        );
        let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
        let neutralized_entity = scope.with_mut(|world| insert_registration_test_script(world, type_id, 0));
        let live_entity = scope.with_mut(|world| insert_registration_test_script(world, type_id, 77));
        let active_info = scope.with_mut(|world| {
            world
                .resource::<ScriptTypeMap>()
                .get(type_id)
                .expect("active registration")
                .clone()
        });

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::InvalidArgument);
        scope.with_mut(|world| {
            assert_eq!(world.resource::<ScriptTypeMap>().get(type_id), Some(&active_info));
        });
        scope.with_mut(|world| assert!(!world.resource::<ScriptTypeMap>().registration_set_active()));
        scope.with_mut(|world| {
            assert!(world.resource::<FieldMapResource>().get_by_id(entry.type_id).is_some());
        });
        scope.with_mut(|world| {
            let store = world.resource::<ManagedScriptStore>();
            assert!(store.contains(neutralized_entity, type_id));
            assert_eq!(
                store
                    .get(live_entity, type_id)
                    .expect("live storage remains")
                    .slot()
                    .gc_handle,
                77
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_changed_layout_replaces_neutralized_storage_with_live_fields_and_types() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.ChangedLayoutScript";
        let (entry, entity) = stored_script(scope, name);
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native(name.to_owned());
        pending.set_enabled(name, false);
        scope.with_mut(|world| world.add_component(entity, pending));

        let changed = acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: entry.type_id,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: acacia_script_fields::field_map::DYNAMIC_TAG_F64,
                ecs_offset: 0,
                name: "Value".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::new(),
        })
        .unwrap();
        assert_ne!(changed.layout_fingerprint, entry.layout_fingerprint);

        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&changed), &[name]),
            StatusCode::Ok
        );

        scope.with_mut(|world| {
            let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
            let script_types = world.resource::<ScriptTypeMap>();
            let info = script_types.get(type_id).expect("updated registration");
            assert_eq!(info.layout_fingerprint, changed.layout_fingerprint);
            assert_eq!(
                (info.field_blob_size, info.field_blob_alignment, info.user_field_size),
                (8, 8, 8)
            );
            drop(script_types);
            assert_waits_by_field_name(world, entity, name, &entry);
            let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
            let old_types = pending.live_field_types(name).expect("old field types recorded");
            assert_eq!(
                old_types.get("Value"),
                Some(&acacia_script_fields::LiveFieldType::scalar(
                    acacia_script_fields::field_map::DYNAMIC_TAG_I32
                ))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn authored_records_stay_strict_while_live_records_keep_initializers_on_mismatch() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.StrictVsLive";
        let mut entry = fixed_i32_field_map_entry(name, "Count");
        entry.default_blob = 55i32.to_le_bytes().to_vec();
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
            StatusCode::Ok
        );
        let type_id = ScriptTypeId::from_raw_unchecked(entry.type_id);
        let (authored_entity, live_entity) = scope.with_mut(|world| {
            PendingScriptFields::register(world);
            let authored_entity = world.spawn();
            let mut authored = PendingScriptFields::default();
            authored.insert_authored_fields(name.to_owned(), authored_fields("Count = \"text\""));
            world.add_component(authored_entity, authored);

            let live_entity = world.spawn();
            let mut live = PendingScriptFields::default();
            live.insert_live_fields_with_enabled(
                name.to_owned(),
                authored_fields("Count = \"text\""),
                true,
                acacia_script_fields::LiveScriptFieldTypes::from_iter_fields([(
                    "Count".to_owned(),
                    acacia_script_fields::LiveFieldType::scalar(acacia_script_fields::field_map::DYNAMIC_TAG_STRING),
                )]),
            );
            world.add_component(live_entity, live);
            (authored_entity, live_entity)
        });

        assert_eq!(
            acacia_script_attach(
                FfiEntity::from(authored_entity),
                FfiScriptTypeId(entry.type_id),
                FfiGCHandle(101),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_script_attach(
                FfiEntity::from(live_entity),
                FfiScriptTypeId(entry.type_id),
                FfiGCHandle(102),
            ),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let store = world.resource::<ManagedScriptStore>();
            let fixed = store
                .get(live_entity, type_id)
                .expect("live script attached with initializer")
                .fixed_fields();
            assert_eq!(i32::from_le_bytes(fixed.try_into().unwrap()), 55);
        });
    })
    .expect("no world is bound");
}

#[test]
fn failed_registration_sets_preserve_active_metadata_and_native_registry() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let active_name = "Game.ReloadableScript";
        let active = fixed_i32_field_map_entry(active_name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&active), &[active_name]),
            StatusCode::Ok
        );
        let active_type_id = ScriptTypeId::from_raw_unchecked(active.type_id);
        let live_entity = scope.with_mut(|world| insert_registration_test_script(world, active_type_id, 77));
        let active_info = scope.with_mut(|world| {
            world
                .resource::<ScriptTypeMap>()
                .get(active_type_id)
                .expect("active registration")
                .clone()
        });
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        let changed = fixed_i32_field_map_entry(active_name, "RenamedValue");
        assert_ne!(changed.layout_fingerprint, active.layout_fingerprint);
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&changed), &[active_name]),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<ScriptTypeMap>().get(active_type_id),
                Some(&active_info)
            );
        });
        scope.with_mut(|world| {
            let field_map = world.resource::<FieldMapResource>();
            let retained = field_map
                .get_by_id(active.type_id)
                .expect("previous field map remains active");
            assert_eq!(retained.layout_fingerprint, active.layout_fingerprint);
            assert_eq!(retained.fields[0].name, "Value");
            assert_eq!(
                world
                    .resource::<ManagedScriptStore>()
                    .get(live_entity, active_type_id)
                    .expect("live storage remains")
                    .slot()
                    .gc_handle,
                77
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn field_map_load_registers_the_shipped_subset_and_quarantines_the_rest() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let shipped_name = "Game.ShippedScript";
        let shipped = fixed_i32_field_map_entry(shipped_name, "Value");
        let unshipped_name = "Game.UnshippedScript";
        let unshipped = fixed_i32_field_map_entry(unshipped_name, "Value");

        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        for (entry, name) in [(&shipped, shipped_name), (&unshipped, unshipped_name)] {
            assert_eq!(
                register_type_with_metadata(FfiScriptTypeId(entry.type_id), name, entry.layout_fingerprint,),
                StatusCode::Ok
            );
        }
        let path = write_field_map(std::slice::from_ref(&shipped), &[(shipped_name, shipped.type_id)]);
        assert_eq!(
            call_field_map_load(&path),
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );
        remove_field_map_pair(&path);

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            let shipped_info = script_types
                .get(ScriptTypeId::from_raw_unchecked(shipped.type_id))
                .expect("the shipped script still registers beside a quarantined one");
            assert_eq!(shipped_info.user_field_size, shipped.blob_size as usize);
            assert!(
                script_types
                    .get(ScriptTypeId::from_raw_unchecked(unshipped.type_id))
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_id(unshipped.type_id)
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            let quarantine = world.resource::<ScriptQuarantine>();
            assert_eq!(quarantine.len(), 1);
            assert!(
                quarantine
                    .reason(unshipped_name)
                    .expect("quarantine reason")
                    .contains("absent from the paired behavior manifest")
            );
        });
    })
    .expect("no world is bound");
}
