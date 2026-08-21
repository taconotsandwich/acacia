use super::*;

#[test]
fn dispatch_activity_hooks_install_once_across_metadata_revisions() {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");

    let mut map = ScriptTypeMap::new();
    register(
        &mut map,
        ScriptTypeId(1),
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    world.insert_resource(map);

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(hook_installation_count(&world), 1);

    for _ in 0..4_096 {
        assert!(ensure_dispatch_index(&mut world));
    }
    assert_eq!(hook_installation_count(&world), 1);

    register(
        world.resource_mut::<ScriptTypeMap>(),
        ScriptTypeId(2),
        CallbackMask(CallbackMask::CB_FIXED),
    );
    assert!(ensure_dispatch_index(&mut world));

    assert_eq!(hook_installation_count(&world), 1);
}

#[test]
fn replacing_or_removing_type_map_preserves_installed_activity_hooks() {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");

    let mut original_map = ScriptTypeMap::new();
    register(&mut original_map, ScriptTypeId(10), CallbackMask::ALL);
    world.insert_resource(original_map);
    assert!(ensure_dispatch_index(&mut world));

    let mut replacement_map = ScriptTypeMap::new();
    register(&mut replacement_map, ScriptTypeId(20), CallbackMask::ALL);
    world.insert_resource(replacement_map);
    assert!(ensure_dispatch_index(&mut world));

    assert_eq!(hook_installation_count(&world), 1);

    world.remove_resource::<ScriptTypeMap>();
    assert!(!ensure_dispatch_index(&mut world));
    assert!(world.get_resource::<ScriptDispatchIndex>().is_none());
    assert_eq!(hook_installation_count(&world), 1);

    let mut restored_map = ScriptTypeMap::new();
    register(&mut restored_map, ScriptTypeId(30), CallbackMask::ALL);
    world.insert_resource(restored_map);
    assert!(ensure_dispatch_index(&mut world));

    assert_eq!(hook_installation_count(&world), 1);
}

#[test]
fn metadata_revision_reorders_without_rebuilding() {
    let type_a = ScriptTypeId(1);
    let type_b = ScriptTypeId(2);
    let mut map = ScriptTypeMap::new();
    register(&mut map, type_a, CallbackMask::ALL);
    register(&mut map, type_b, CallbackMask::ALL);
    let entity_a = Entity::new(1, 1);
    let entity_b = Entity::new(2, 1);
    let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
    index.upsert(
        DispatchIndexKey {
            entity: entity_b,
            script_type_id: type_b,
        },
        20,
        20,
        &slot(entity_b, 20, CallbackMask::ALL),
        &map,
        true,
    );
    index.upsert(
        DispatchIndexKey {
            entity: entity_a,
            script_type_id: type_a,
        },
        10,
        10,
        &slot(entity_a, 10, CallbackMask::ALL),
        &map,
        true,
    );
    index.prepare_dispatch();
    assert_eq!(
        index
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![10, 20]
    );

    map.set_execution_order(type_b, -10);
    index.upsert(
        DispatchIndexKey {
            entity: entity_a,
            script_type_id: type_a,
        },
        10,
        10,
        &slot(entity_a, 10, CallbackMask::ALL),
        &map,
        true,
    );
    let mut world = World::new();
    world.insert_resource(map);
    index.synchronize_metadata(&world);
    index.prepare_dispatch();

    assert_eq!(
        index
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![20, 10]
    );
    assert_eq!(index.rebuild_count(), 0);
    assert_eq!(index.metadata_sync_count(), 1);
}

#[test]
fn metadata_sync_readds_live_storage_when_type_is_reregistered() {
    let script_type = ScriptTypeId(21);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, CallbackMask(CallbackMask::CB_UPDATE));
    world.insert_resource(map);
    let entity = world.spawn();
    let script_slot = slot(entity, 21, CallbackMask(CallbackMask::CB_UPDATE));
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type,
            ManagedScriptEntry::new(script_slot, Vec::new()),
            0,
        )
        .unwrap();
    world.insert_resource(store);

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 1);

    let map = world.resource_mut::<ScriptTypeMap>();
    map.begin_registration_set();
    map.commit_registration_set();
    assert!(ensure_dispatch_index(&mut world));
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(entity, script_type));

    let map = world.resource_mut::<ScriptTypeMap>();
    map.begin_registration_set();
    register(map, script_type, CallbackMask(CallbackMask::CB_FIXED));
    map.commit_registration_set();
    assert!(ensure_dispatch_index(&mut world));

    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), 1);
    assert_eq!(
        index
            .tick_phase(CallbackMask::CB_FIXED)
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![21]
    );
    assert_eq!(
        index
            .update_phase()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        Vec::<u64>::new()
    );
}

#[test]
fn full_rebuild_uses_registered_callback_mask_instead_of_stale_slot_mask() {
    let script_type = ScriptTypeId(22);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, CallbackMask(CallbackMask::CB_FIXED));
    world.insert_resource(map);
    let entity = world.spawn();
    let stale_slot = slot(entity, 22, CallbackMask(CallbackMask::CB_LATE));
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type,
            ManagedScriptEntry::new(stale_slot, Vec::new()),
            0,
        )
        .unwrap();
    world.insert_resource(store);

    assert!(ensure_dispatch_index(&mut world));

    let index = world.resource::<ScriptDispatchIndex>();
    let entry = index.ordered().next().expect("rebuilt script entry");
    assert_eq!(entry.callback_mask, CallbackMask::CB_FIXED);
    assert_eq!(index.tick_phase(CallbackMask::CB_FIXED).count(), 1);
    assert_eq!(index.tick_phase(CallbackMask::CB_LATE).count(), 0);
}
