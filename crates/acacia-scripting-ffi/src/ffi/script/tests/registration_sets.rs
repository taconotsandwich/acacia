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
    assert!(world
        .resource::<ScriptTypeMap>()
        .active_info(type_id)
        .is_none());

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
fn registration_commit_mismatch_rolls_back_and_reinserts_active_field_map() {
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
    let active_info = world
        .resource::<ScriptTypeMap>()
        .active_info(type_id)
        .expect("active registration")
        .clone();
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
        StatusCode::InternalError
    );

    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert_eq!(script_types.active_info(type_id), Some(&active_info));
    assert_eq!(world.component_registry().iter().count(), registry_len);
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
    assert!(world
        .resource::<ScriptTypeMap>()
        .get(ScriptTypeId(first.type_id))
        .is_some());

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
    assert!(world
        .resource::<ScriptTypeMap>()
        .registration_snapshot()
        .is_empty());
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(second.type_id)
        .is_none());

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
    pending.insert_authored(retained_name.to_owned(), b"value = 7".to_vec());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(entity, type_id));

    assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
    assert!(!world.resource::<ScriptTypeMap>().is_registered(type_id));
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(entry.type_id)
        .is_none());
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity, type_id));
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("unrelated pending script must remain");
    assert!(pending.origin(name).is_none());
    assert_eq!(
        pending.scripts.get(retained_name).map(Vec::as_slice),
        Some(b"value = 7".as_slice())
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
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(entry.type_id)
        .is_some());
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

    let extra_name = "Game.UnshippedScript";
    let extra = fixed_i32_field_map_entry(extra_name, "Value");
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(
        register_type_with_metadata(
            FfiScriptTypeId(extra.type_id),
            extra_name,
            extra.layout_fingerprint,
        ),
        StatusCode::Ok
    );
    let mismatched_path = write_field_map(
        std::slice::from_ref(&active),
        &[(active_name, active.type_id)],
    );
    assert_eq!(
        call_field_map_load(&mismatched_path),
        StatusCode::InternalError
    );
    remove_field_map_pair(&mismatched_path);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(active_type_id),
        Some(&active_info)
    );
    assert!(!world.resource::<ScriptTypeMap>().registration_set_active());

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
    let retained = world
        .resource::<FieldMapResource>()
        .get_by_id(active.type_id)
        .expect("previous field map remains active");
    assert_eq!(retained.layout_fingerprint, active.layout_fingerprint);
    assert_eq!(retained.fields[0].name, "Value");

    clear_world_ptr();
}

#[test]
fn field_map_load_rejects_historical_alias_as_runtime_registration() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let stale_type_id = field_map_script_type_id();
    assert_eq!(register_type(stale_type_id), StatusCode::Ok);
    let canonical_name = "Game.RenamedScript";
    let canonical_type_id = xxhash_rust::xxh64::xxh64(canonical_name.as_bytes(), 0);
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: canonical_type_id,
        layout_fingerprint: 0,
        network_schema_id: 0,
        type_aliases: vec![stale_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(canonical_name, canonical_type_id)],
    );

    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);

    assert_eq!(status, StatusCode::InternalError);
    assert!(world.get_resource::<FieldMapResource>().is_none());
    clear_world_ptr();
}

#[test]
fn sealed_field_map_accepts_exact_registration_and_rejects_alias_rewrite() {
    let mut world = setup_world();
    let canonical_type_id = field_map_script_type_id();
    let alias_type_id = FfiScriptTypeId(xxhash_rust::xxh64::xxh64(b"Old.TestScript", 0));
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: canonical_type_id.0,
        layout_fingerprint: 0,
        network_schema_id: 0,
        type_aliases: vec![alias_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(FIELD_MAP_SCRIPT_NAME, canonical_type_id.0)],
    );
    let field_map_bytes = std::fs::read(&path).unwrap();
    let behavior_manifest_bytes =
        std::fs::read(path.parent().unwrap().join("behavior_manifest.json")).unwrap();
    let resource = acacia_scripting_core::field_map::parse_named_field_map(
        &field_map_bytes,
        &behavior_manifest_bytes,
    )
    .unwrap();
    remove_field_map_pair(&path);
    world.insert_resource(resource);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        register_type_with_metadata(
            canonical_type_id,
            FIELD_MAP_SCRIPT_NAME,
            entry.layout_fingerprint,
        ),
        StatusCode::Ok
    );
    assert_eq!(register_type(alias_type_id), StatusCode::InvalidArgument);
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(script_types.is_registered(ScriptTypeId::from(canonical_type_id)));
    assert!(!script_types.is_registered(ScriptTypeId::from(alias_type_id)));

    clear_world_ptr();
}
