use super::support::*;

#[test]
fn registration_commit_applies_staged_storage_and_preserves_field_map() {
    let mut world = setup_world();
    let name = "Game.PreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    enter_world(&mut world, |scope| {
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
        let type_id = ScriptTypeId(entry.type_id);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ScriptTypeMap>()
                    .active_info(type_id)
                    .is_none()
            );
        });

        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            let active = script_types
                .active_info(type_id)
                .expect("active registration");
            assert_eq!(active.user_field_size, entry.blob_size as usize);
            assert_eq!(active.field_blob_size, entry.blob_size as usize);
            assert_eq!(active.field_blob_alignment, entry.blob_alignment as usize);
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<FieldMapResource>().instance_id(),
                field_map_instance_id
            );
        });
    })
    .expect("no world is bound");
}
#[test]
fn registration_commit_aborts_when_field_map_is_missing() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::InternalError
        );
        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            assert!(script_types.registration_snapshot().is_empty());
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| assert!(world.get_resource::<FieldMapResource>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn registration_commit_without_staged_set_preserves_active_state() {
    let mut world = setup_world();
    let name = "Game.ActivePreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
        assert_eq!(acacia_script_registration_commit(), StatusCode::Ok);

        let type_id = ScriptTypeId(entry.type_id);
        let active_info = scope.with_mut(|world| {
            world
                .resource::<ScriptTypeMap>()
                .active_info(type_id)
                .expect("active registration")
                .clone()
        });
        let active_revision =
            scope.with_mut(|world| world.resource::<ScriptTypeMap>().active_revision());
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            assert_eq!(script_types.active_info(type_id), Some(&active_info));
            assert_eq!(script_types.active_revision(), active_revision);
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<FieldMapResource>().instance_id(),
                field_map_instance_id
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn registration_commit_accepts_empty_staged_set_with_empty_field_map() {
    let mut world = setup_world();
    let field_map = preloaded_named_field_map(&[], &[]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    enter_world(&mut world, |scope| {
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(acacia_script_registration_commit(), StatusCode::Ok);

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            assert!(script_types.registration_snapshot().is_empty());
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<FieldMapResource>().instance_id(),
                field_map_instance_id
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn registration_commit_quarantines_a_layout_mismatch_and_keeps_authored_fields() {
    let mut world = setup_world();
    let name = "Game.ReloadablePreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
        assert_eq!(acacia_script_registration_commit(), StatusCode::Ok);

        let type_id = ScriptTypeId(entry.type_id);
        let entity = scope.with_mut(|world| world.spawn());
        let authored = authored_fields("value = 7");
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields(name.to_owned(), authored.clone());
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(entity, pending));
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());
        let mismatched_fingerprint = if entry.layout_fingerprint == u64::MAX {
            1
        } else {
            entry.layout_fingerprint + 1
        };

        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                mismatched_fingerprint,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert!(!script_types.registration_set_active());
            assert!(
                script_types.active_info(type_id).is_none(),
                "a quarantined type must not stay registered"
            );
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| {
            let quarantine = world.resource::<ScriptQuarantine>();
            assert_eq!(quarantine.len(), 1);
            assert!(
                quarantine
                    .reason(name)
                    .expect("quarantine reason")
                    .contains("layout fingerprint")
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<FieldMapResource>().instance_id(),
                field_map_instance_id
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_id(entry.type_id)
                    .expect("active field-map entry")
                    .layout_fingerprint,
                entry.layout_fingerprint
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<PendingScriptFields>(entity)
                    .expect("a quarantined script keeps its authored fields")
                    .scripts
                    .get(name)
                    .map(Vec::as_slice),
                Some(authored.as_slice())
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn registration_commit_registers_the_healthy_subset_beside_a_quarantined_type() {
    let mut world = setup_world();
    let healthy_name = "Game.HealthySubsetScript";
    let healthy = fixed_i32_field_map_entry(healthy_name, "Value");
    let refused_name = "Game.MismatchedSubsetScript";
    let refused = fixed_i32_field_map_entry(refused_name, "Value");
    let field_map = preloaded_named_field_map(
        &[healthy.clone(), refused.clone()],
        &[healthy_name, refused_name],
    );
    world.insert_resource(field_map);
    enter_world(&mut world, |scope| {
        let entity = scope.with_mut(|world| world.spawn());
        let authored = authored_fields("value = 7");
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_fields(refused_name.to_owned(), authored.clone());
        scope.with_mut(PendingScriptFields::register);
        scope.with_mut(|world| world.add_component(entity, pending));
        let mismatched_fingerprint = if refused.layout_fingerprint == u64::MAX {
            1
        } else {
            refused.layout_fingerprint + 1
        };

        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(healthy.type_id),
                healthy_name,
                healthy.layout_fingerprint,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(refused.type_id),
                refused_name,
                mismatched_fingerprint,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            let healthy_info = script_types
                .active_info(ScriptTypeId(healthy.type_id))
                .expect("the healthy script registers beside a quarantined one");
            assert_eq!(healthy_info.user_field_size, healthy.blob_size as usize);
            assert_eq!(healthy_info.field_blob_size, healthy.blob_size as usize);
            assert!(
                script_types
                    .active_info(ScriptTypeId(refused.type_id))
                    .is_none()
            );
        });
        scope.with_mut(|world| {
            let quarantine = world.resource::<ScriptQuarantine>();
            assert_eq!(
                quarantine.iter().map(|(name, _)| name).collect::<Vec<_>>(),
                [refused_name]
            );
            assert!(
                quarantine
                    .reason(refused_name)
                    .expect("quarantine reason")
                    .contains("layout fingerprint")
            );
            assert_eq!(
                world
                    .get_component::<PendingScriptFields>(entity)
                    .expect("a quarantined script keeps its authored fields")
                    .scripts
                    .get(refused_name)
                    .map(Vec::as_slice),
                Some(authored.as_slice())
            );
        });

        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        for (entry, name) in [(&healthy, healthy_name), (&refused, refused_name)] {
            assert_eq!(
                register_type_with_metadata(
                    FfiScriptTypeId(entry.type_id),
                    name,
                    entry.layout_fingerprint,
                ),
                StatusCode::Ok
            );
        }
        assert_eq!(
            acacia_script_registration_commit(),
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );

        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ScriptTypeMap>()
                    .active_info(ScriptTypeId(refused.type_id))
                    .is_some(),
                "the reload that repairs a mismatch registers the quarantined type again"
            );
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .get_resource::<ScriptQuarantine>()
                    .is_none_or(|quarantine| quarantine.is_empty())
            );
        });
    })
    .expect("no world is bound");
}
