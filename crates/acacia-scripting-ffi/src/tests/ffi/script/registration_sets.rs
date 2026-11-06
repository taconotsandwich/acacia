use super::support::*;

#[test]
fn registration_commit_applies_staged_storage_and_preserves_field_map() {
    let mut world = setup_world();
    let name = "Game.PreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    set_world_ptr(&mut world as *mut World);
    let registry_len = world.component_registry().iter().count();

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
    assert!(
        world
            .resource::<ScriptTypeMap>()
            .active_info(type_id)
            .is_none()
    );

    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );

    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    let active = script_types
        .active_info(type_id)
        .expect("active registration");
    assert_eq!(active.user_field_size, entry.blob_size as usize);
    assert_eq!(active.field_blob_size, entry.blob_size as usize);
    assert_eq!(active.field_blob_alignment, entry.blob_alignment as usize);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<FieldMapResource>().instance_id(),
        field_map_instance_id
    );

    clear_world_ptr();
}
#[test]
fn registration_commit_aborts_when_field_map_is_missing() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let registry_len = world.component_registry().iter().count();

    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::InternalError
    );
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert!(script_types.registration_snapshot().is_empty());
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert!(world.get_resource::<FieldMapResource>().is_none());

    clear_world_ptr();
}

#[test]
fn registration_commit_without_staged_set_preserves_active_state() {
    let mut world = setup_world();
    let name = "Game.ActivePreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    set_world_ptr(&mut world as *mut World);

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
    let active_info = world
        .resource::<ScriptTypeMap>()
        .active_info(type_id)
        .expect("active registration")
        .clone();
    let active_revision = world.resource::<ScriptTypeMap>().active_revision();
    let registry_len = world.component_registry().iter().count();

    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::InvalidArgument
    );
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert_eq!(script_types.active_info(type_id), Some(&active_info));
    assert_eq!(script_types.active_revision(), active_revision);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<FieldMapResource>().instance_id(),
        field_map_instance_id
    );

    clear_world_ptr();
}

#[test]
fn registration_commit_accepts_empty_staged_set_with_empty_field_map() {
    let mut world = setup_world();
    let field_map = preloaded_named_field_map(&[], &[]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    set_world_ptr(&mut world as *mut World);

    let registry_len = world.component_registry().iter().count();
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(acacia_script_registration_commit(), StatusCode::Ok);

    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert!(script_types.registration_snapshot().is_empty());
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<FieldMapResource>().instance_id(),
        field_map_instance_id
    );

    clear_world_ptr();
}

#[test]
fn registration_commit_quarantines_a_layout_mismatch_and_keeps_authored_fields() {
    let mut world = setup_world();
    let name = "Game.ReloadablePreloadedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    let field_map = preloaded_named_field_map(std::slice::from_ref(&entry), &[name]);
    let field_map_instance_id = field_map.instance_id();
    world.insert_resource(field_map);
    set_world_ptr(&mut world as *mut World);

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
    let entity = world.spawn();
    let authored = authored_fields("value = 7");
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(name.to_owned(), authored.clone());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    let registry_len = world.component_registry().iter().count();
    let mismatched_fingerprint = if entry.layout_fingerprint == u64::MAX {
        1
    } else {
        entry.layout_fingerprint + 1
    };

    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(
        register_type_with_metadata(FfiScriptTypeId(entry.type_id), name, mismatched_fingerprint,),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );

    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert!(
        script_types.active_info(type_id).is_none(),
        "a quarantined type must not stay registered"
    );
    assert_eq!(world.component_registry().iter().count(), registry_len);
    let quarantine = world.resource::<ScriptQuarantine>();
    assert_eq!(quarantine.len(), 1);
    assert!(
        quarantine
            .reason(name)
            .expect("quarantine reason")
            .contains("layout fingerprint")
    );
    assert_eq!(
        world.resource::<FieldMapResource>().instance_id(),
        field_map_instance_id
    );
    assert_eq!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(entry.type_id)
            .expect("active field-map entry")
            .layout_fingerprint,
        entry.layout_fingerprint
    );
    assert_eq!(
        world
            .get_component::<PendingScriptFields>(entity)
            .expect("a quarantined script keeps its authored fields")
            .scripts
            .get(name)
            .map(Vec::as_slice),
        Some(authored.as_slice())
    );

    clear_world_ptr();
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
    set_world_ptr(&mut world as *mut World);

    let entity = world.spawn();
    let authored = authored_fields("value = 7");
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(refused_name.to_owned(), authored.clone());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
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

    assert!(
        world
            .resource::<ScriptTypeMap>()
            .active_info(ScriptTypeId(refused.type_id))
            .is_some(),
        "the reload that repairs a mismatch registers the quarantined type again"
    );
    assert!(
        world
            .get_resource::<ScriptQuarantine>()
            .is_none_or(|quarantine| quarantine.is_empty())
    );

    clear_world_ptr();
}

#[test]
fn registration_set_commit_replaces_removed_types_and_accepts_empty_set() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let first_name = "Game.FirstScript";
    let first = fixed_i32_field_map_entry(first_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&first), &[first_name]),
        StatusCode::Ok
    );
    assert!(
        world
            .resource::<ScriptTypeMap>()
            .get(ScriptTypeId(first.type_id))
            .is_some()
    );

    let second_name = "Game.SecondScript";
    let second = fixed_i32_field_map_entry(second_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&second), &[second_name]),
        StatusCode::Ok
    );
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(script_types.get(ScriptTypeId(first.type_id)).is_none());
    assert!(script_types.get(ScriptTypeId(second.type_id)).is_some());
    let field_map = world.resource::<FieldMapResource>();
    assert!(field_map.get_by_id(first.type_id).is_none());
    assert!(field_map.get_by_id(second.type_id).is_some());

    assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
    assert!(
        world
            .resource::<ScriptTypeMap>()
            .registration_snapshot()
            .is_empty()
    );
    assert!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(second.type_id)
            .is_none()
    );

    clear_world_ptr();
}

#[test]
fn registration_set_commit_purges_removed_neutralized_storage() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "Game.RemovedNeutralizedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
        StatusCode::Ok
    );
    let type_id = ScriptTypeId(entry.type_id);
    let entity = insert_registration_test_script(&mut world, type_id, 0);
    let retained_name = "Game.RetainedPendingScript";
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native(name.to_owned());
    let retained_payload = authored_fields("value = 7");
    pending.insert_authored_fields(retained_name.to_owned(), retained_payload.clone());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    assert!(
        world
            .resource::<ManagedScriptStore>()
            .contains(entity, type_id)
    );

    assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
    assert!(!world.resource::<ScriptTypeMap>().is_registered(type_id));
    assert!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(entry.type_id)
            .is_none()
    );
    assert!(
        !world
            .resource::<ManagedScriptStore>()
            .contains(entity, type_id)
    );
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("unrelated pending script must remain");
    assert!(pending.origin(name).is_none());
    assert_eq!(
        pending.scripts.get(retained_name).map(Vec::as_slice),
        Some(retained_payload.as_slice())
    );

    clear_world_ptr();
}

#[test]
fn registration_set_rejects_live_type_removal_without_partial_cleanup() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "Game.LiveReloadScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
        StatusCode::Ok
    );
    let type_id = ScriptTypeId(entry.type_id);
    let neutralized_entity = insert_registration_test_script(&mut world, type_id, 0);
    let live_entity = insert_registration_test_script(&mut world, type_id, 77);
    let active_info = world
        .resource::<ScriptTypeMap>()
        .get(type_id)
        .expect("active registration")
        .clone();

    assert_eq!(
        load_staged_registration_set(&[], &[]),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(type_id),
        Some(&active_info)
    );
    assert!(!world.resource::<ScriptTypeMap>().registration_set_active());
    assert!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(entry.type_id)
            .is_some()
    );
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

    clear_world_ptr();
}

#[test]
fn failed_registration_sets_preserve_active_metadata_and_native_registry() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let active_name = "Game.ReloadableScript";
    let active = fixed_i32_field_map_entry(active_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&active), &[active_name]),
        StatusCode::Ok
    );
    let active_type_id = ScriptTypeId(active.type_id);
    let active_info = world
        .resource::<ScriptTypeMap>()
        .get(active_type_id)
        .expect("active registration")
        .clone();
    let registry_len = world.component_registry().iter().count();

    let changed = fixed_i32_field_map_entry(active_name, "RenamedValue");
    assert_ne!(changed.layout_fingerprint, active.layout_fingerprint);
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&changed), &[active_name]),
        StatusCode::InvalidArgument
    );
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(active_type_id),
        Some(&active_info)
    );
    let field_map = world.resource::<FieldMapResource>();
    let retained = field_map
        .get_by_id(active.type_id)
        .expect("previous field map remains active");
    assert_eq!(retained.layout_fingerprint, active.layout_fingerprint);
    assert_eq!(retained.fields[0].name, "Value");

    clear_world_ptr();
}

#[test]
fn field_map_load_registers_the_shipped_subset_and_quarantines_the_rest() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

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

    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    let shipped_info = script_types
        .get(ScriptTypeId(shipped.type_id))
        .expect("the shipped script still registers beside a quarantined one");
    assert_eq!(shipped_info.user_field_size, shipped.blob_size as usize);
    assert!(script_types.get(ScriptTypeId(unshipped.type_id)).is_none());
    assert!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(unshipped.type_id)
            .is_none()
    );
    let quarantine = world.resource::<ScriptQuarantine>();
    assert_eq!(quarantine.len(), 1);
    assert!(
        quarantine
            .reason(unshipped_name)
            .expect("quarantine reason")
            .contains("absent from the paired behavior manifest")
    );

    clear_world_ptr();
}
