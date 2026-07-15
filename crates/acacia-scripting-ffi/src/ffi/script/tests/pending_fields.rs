use super::support::*;

#[test]
fn pending_script_blob_matches_full_or_simple_type_name() {
    let mut world = setup_world();
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"speed = 3.5\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(entity, pending);

    assert_eq!(
        pending_script_blob(&world, entity, "Game.Scripts.TestScript"),
        Some(b"speed = 3.5\n".to_vec())
    );
    assert_eq!(
        pending_script_blob(&world, entity, "TestScript"),
        Some(b"speed = 3.5\n".to_vec())
    );
}

#[test]
fn existing_native_intent_accepts_absent_nullable_dynamic_storage() {
    let mut world = setup_world();
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                replication: Default::default(),
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "optional".to_string(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native(FIELD_MAP_SCRIPT_NAME.to_string());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    assert_eq!(
        acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(script_dynamic_fields(&world, entity).is_empty());
    assert_eq!(
        world
            .get_component::<PendingScriptFields>(entity)
            .and_then(|pending| pending.origin(FIELD_MAP_SCRIPT_NAME)),
        Some(acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage)
    );

    clear_world_ptr();
}
