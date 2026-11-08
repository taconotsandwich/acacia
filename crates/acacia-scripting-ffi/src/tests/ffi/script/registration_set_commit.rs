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
                    .get(ScriptTypeId(first.type_id))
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
            assert!(script_types.get(ScriptTypeId(first.type_id)).is_none());
            assert!(script_types.get(ScriptTypeId(second.type_id)).is_some());
        });
        scope.with_mut(|world| {
            let field_map = world.resource::<FieldMapResource>();
            assert!(field_map.get_by_id(first.type_id).is_none());
            assert!(field_map.get_by_id(second.type_id).is_some());
        });

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ScriptTypeMap>()
                    .registration_snapshot()
                    .is_empty()
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_id(second.type_id)
                    .is_none()
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn registration_set_commit_purges_removed_neutralized_storage() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let name = "Game.RemovedNeutralizedScript";
        let entry = fixed_i32_field_map_entry(name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
            StatusCode::Ok
        );
        let type_id = ScriptTypeId(entry.type_id);
        let entity = scope.with_mut(|world| insert_registration_test_script(world, type_id, 0));
        let retained_name = "Game.RetainedPendingScript";
        let mut pending = PendingScriptFields::default();
        pending.insert_existing_native(name.to_owned());
        let retained_payload = authored_fields("value = 7");
        pending.insert_authored_fields(retained_name.to_owned(), retained_payload.clone());
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(entity, pending));
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ManagedScriptStore>()
                    .contains(entity, type_id)
            );
        });

        assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<ScriptTypeMap>().is_registered(type_id)));
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_id(entry.type_id)
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(entity, type_id)
            );
        });
        scope.with_mut(|world| {
            let pending = world
                .get_component::<PendingScriptFields>(entity)
                .expect("unrelated pending script must remain");
            assert!(pending.origin(name).is_none());
            assert_eq!(
                pending.scripts.get(retained_name).map(Vec::as_slice),
                Some(retained_payload.as_slice())
            );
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
        let type_id = ScriptTypeId(entry.type_id);
        let neutralized_entity =
            scope.with_mut(|world| insert_registration_test_script(world, type_id, 0));
        let live_entity =
            scope.with_mut(|world| insert_registration_test_script(world, type_id, 77));
        let active_info = scope.with_mut(|world| {
            world
                .resource::<ScriptTypeMap>()
                .get(type_id)
                .expect("active registration")
                .clone()
        });

        assert_eq!(
            load_staged_registration_set(&[], &[]),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<ScriptTypeMap>().get(type_id),
                Some(&active_info)
            );
        });
        scope.with_mut(|world| {
            assert!(!world.resource::<ScriptTypeMap>().registration_set_active())
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_id(entry.type_id)
                    .is_some()
            );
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
fn failed_registration_sets_preserve_active_metadata_and_native_registry() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let active_name = "Game.ReloadableScript";
        let active = fixed_i32_field_map_entry(active_name, "Value");
        assert_eq!(
            load_staged_registration_set(std::slice::from_ref(&active), &[active_name]),
            StatusCode::Ok
        );
        let active_type_id = ScriptTypeId(active.type_id);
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
                register_type_with_metadata(
                    FfiScriptTypeId(entry.type_id),
                    name,
                    entry.layout_fingerprint,
                ),
                StatusCode::Ok
            );
        }
        let path = write_field_map(
            std::slice::from_ref(&shipped),
            &[(shipped_name, shipped.type_id)],
        );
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
                .get(ScriptTypeId(shipped.type_id))
                .expect("the shipped script still registers beside a quarantined one");
            assert_eq!(shipped_info.user_field_size, shipped.blob_size as usize);
            assert!(script_types.get(ScriptTypeId(unshipped.type_id)).is_none());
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
