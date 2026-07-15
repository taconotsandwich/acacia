use super::support::*;

#[test]
fn cloning_pending_script_fields_yields_independent_maps() {
    // A `PendingScriptFields` cloned during the spawn-to-first-attach window must
    // be a deep copy: the two entities' maps must own disjoint heap storage, or
    // dropping both double-frees the aliased `Vec<u8>` blobs. No script is
    // registered here, so the reshell observer is a no-op and this exercises the
    // clone glue alone.
    let mut world = setup_world();
    PendingScriptFields::register(&mut world);

    let source = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("EnemyAI".to_string(), vec![0x42, 0x00, 0x80, 0xBF]);
    world.add_component(source, pending);

    let clone = world
        .clone_entity_recursive(source, None, None)
        .expect("clone succeeds");

    // Deterministic no-alias proof: the cloned blob must live at a *different*
    // address than the source's. A raw memcpy would share the same allocation
    // (identical pointer) and double-free on drop.
    let src_ptr = world
        .get_component::<PendingScriptFields>(source)
        .and_then(|p| p.scripts.get("EnemyAI"))
        .map(|b| b.as_ptr())
        .expect("source pending present");
    let clone_ptr = world
        .get_component::<PendingScriptFields>(clone)
        .and_then(|p| p.scripts.get("EnemyAI"))
        .map(|b| b.as_ptr())
        .expect("clone pending present");
    assert_ne!(
        src_ptr, clone_ptr,
        "cloned map must own an independent allocation, not alias the source"
    );

    // Consuming/mutating the clone's map leaves the source untouched.
    {
        let clone_pending = world
            .get_component_mut::<PendingScriptFields>(clone)
            .expect("clone pending present");
        clone_pending.scripts.clear();
        clone_pending
            .scripts
            .insert("Other".to_string(), vec![1, 2, 3]);
    }
    let src_pending = world
        .get_component::<PendingScriptFields>(source)
        .expect("source pending present");
    assert_eq!(
        src_pending.scripts.get("EnemyAI"),
        Some(&vec![0x42, 0x00, 0x80, 0xBF]),
        "source map is unchanged by clone mutation"
    );
    assert!(
        !src_pending.scripts.contains_key("Other"),
        "the clone's inserted key must not leak into the source"
    );

    // Both entities despawn without a double-free (independent allocations).
    assert!(world.despawn(clone));
    assert!(world.despawn(source));
}

#[test]
fn clone_merges_slot_reshell_into_existing_pending_fields() {
    // The source carries BOTH a live managed entry (TestScript) AND unconsumed
    // PendingScriptFields for a *different* script type -- the raw FFI attach
    // path does not consume pending. The clone must end up with both: the
    // slot-derived reshell entry AND the deep-cloned authored entry (union, no
    // side dropped).
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    // Claim the type id WITH clone glue up front so the lingering pending is
    // deep-cloned (attach_scripted_entity's plain registration is then a no-op
    // -- first registration for a type id fixes its clone glue).
    PendingScriptFields::register(&mut world);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);

    // Model the raw-attach window: a live slot PLUS lingering authored fields for
    // a second, unrelated script type.
    let mut lingering = PendingScriptFields::default();
    lingering
        .scripts
        .insert("OtherScript".to_string(), b"hp = 10\n".to_vec());
    world.add_component(source_entity, lingering);

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds");

    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged for reattach");
    assert_eq!(
        clone_pending.scripts.len(),
        2,
        "both the slot reshell and the authored pending entry survive"
    );
    let test_blob = clone_pending
        .scripts
        .get("TestScript")
        .expect("slot reshell entry present");
    assert_eq!(
        f32::from_le_bytes(test_blob[..].try_into().unwrap()),
        3.5,
        "reshell carries the live slot's field blob"
    );
    assert_eq!(
        clone_pending.scripts.get("OtherScript").map(Vec::as_slice),
        Some(b"hp = 10\n".as_slice()),
        "authored pending entry is deep-copied onto the clone"
    );

    // Source is unaffected: its lingering authored entry is intact, and the
    // reshell entry belongs to the clone only.
    let source_pending = world
        .get_component::<PendingScriptFields>(source_entity)
        .expect("source still carries its authored fields");
    assert_eq!(source_pending.scripts.len(), 1);
    assert_eq!(
        source_pending.scripts.get("OtherScript").map(Vec::as_slice),
        Some(b"hp = 10\n".as_slice())
    );
    assert!(
        !source_pending.scripts.contains_key("TestScript"),
        "the reshell entry must not appear on the source"
    );

    clear_world_ptr();
}

#[test]
fn clone_reshell_wins_over_colliding_pending_entry() {
    // The source carries a live managed entry for TestScript AND a lingering
    // PendingScriptFields entry for the SAME script type. The clone must not end
    // up with two entries for one script (which would build two managed shells);
    // the slot-derived reshell wins on collision.
    let canonical_name = "Game.TestScript";
    let historical_name = "Legacy.Gameplay.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map_with_aliases(vec![
        xxhash_rust::xxh64::xxh64(historical_name.as_bytes(), 0),
    ]));
    set_world_ptr(&mut world as *mut World);
    PendingScriptFields::register(&mut world);
    assert_eq!(
        register_type_with_metadata(TYPE_ID, canonical_name, TEST_LAYOUT_FINGERPRINT),
        StatusCode::Ok
    );

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);

    // Lingering authored entry for the SAME type, with different bytes.
    let mut lingering = PendingScriptFields::default();
    lingering.insert_authored(canonical_name.to_string(), b"speed = 0.5\n".to_vec());
    lingering.insert_authored("TestScript".to_string(), b"speed = 1.0\n".to_vec());
    lingering.insert_authored(historical_name.to_string(), b"speed = 1.5\n".to_vec());
    world.add_component(source_entity, lingering);

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds");

    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged");
    assert_eq!(
        clone_pending.scripts.len(),
        1,
        "one script type yields exactly one pending entry -- no duplicate shell"
    );
    let blob = clone_pending
        .scripts
        .get(canonical_name)
        .expect("reshell entry present");
    assert!(!clone_pending.scripts.contains_key("TestScript"));
    assert!(!clone_pending.scripts.contains_key(historical_name));
    // Slot-derived reshell wins: 4 raw fixed-field blob bytes (3.5), NOT the
    // authored TOML text.
    assert_eq!(blob.len(), 4, "slot reshell blob wins over authored TOML");
    assert_eq!(f32::from_le_bytes(blob[..].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn clone_deep_copies_dynamic_script_fields() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        replication: Default::default(),
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "label".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut label_default = 7i32.to_le_bytes().to_vec();
    label_default.extend_from_slice(b"Default");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases: vec![],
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
        .expect("seal canonical v7 field-map fixture"),
    ]));
    crate::systems::install_script_clone_observer(&mut world);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"label = \"Spawned\"\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    // Model a fully-attached prototype: the runtime consumes PendingScriptFields
    // once the managed instance exists, so a real clone never aliases it.
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(entity), None, None)
        .expect("clone succeeds");

    let clone_value = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|d| d.get(TYPE_ID.0, "label"))
        .expect("clone has its own dynamic field storage")
        .bytes
        .clone();
    assert_eq!(
        dynamic_binary_to_toml(&clone_value, &label_field),
        Some(toml::Value::String("Spawned".to_string()))
    );

    assert_eq!(
        acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xCAFE)),
        StatusCode::Ok
    );
    let attached_clone_value = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|fields| fields.get(TYPE_ID.0, "label"))
        .expect("clone keeps its dynamic value through reattach")
        .bytes
        .clone();
    assert_eq!(attached_clone_value, clone_value);

    world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(acacia_core::Entity::from(entity))
        .expect("source dynamic fields")
        .remove_script(TYPE_ID.0);
    let clone_value_after = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|d| d.get(TYPE_ID.0, "label"))
        .expect("clone dynamic field survives source mutation")
        .bytes
        .clone();
    assert_eq!(clone_value_after, clone_value);

    clear_world_ptr();
}

// --- Execution order tests ---
