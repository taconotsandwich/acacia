use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn delayed_placeholder_adoption_keeps_store_order_after_rebuild() {
    let script_type = ScriptTypeId::from_raw_unchecked(22);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let early = world.spawn();
    let late = world.spawn();

    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, mask);
    world.insert_resource(map);

    let placeholder = slot(early, 0, mask);
    let late_slot = slot(late, 20, mask);
    let mut store = ManagedScriptStore::new();
    store
        .insert(early, script_type, ManagedScriptEntry::new(placeholder, Vec::new()), 0)
        .unwrap();
    store
        .insert(late, script_type, ManagedScriptEntry::new(late_slot, Vec::new()), 0)
        .unwrap();
    world.insert_resource(store);
    acacia_scripting_core::managed_component::attach(&mut world, early, script_type, true);
    acacia_scripting_core::managed_component::attach(&mut world, late, script_type, true);

    assert!(ensure_dispatch_index(&mut world));
    let adopted = slot(early, 10, mask);
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    assert!(
        world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(early, script_type, adopted, 0)
            .unwrap()
    );
    index_attached_script(&mut world, early, script_type, revisions_before);
    assert!(ensure_dispatch_index(&mut world));
    let hot_order = world
        .resource::<ScriptDispatchIndex>()
        .ordered()
        .map(|entry| entry.gc_handle)
        .collect::<Vec<_>>();
    assert_eq!(hot_order, vec![10, 20]);

    world.remove_resource::<ScriptDispatchIndex>();
    assert!(ensure_dispatch_index(&mut world));
    let rebuilt_order = world
        .resource::<ScriptDispatchIndex>()
        .ordered()
        .map(|entry| entry.gc_handle)
        .collect::<Vec<_>>();
    assert_eq!(rebuilt_order, hot_order);
}

#[test]
fn enable_remove_and_entity_lookup_are_incremental() {
    let script_type = ScriptTypeId::from_raw_unchecked(3);
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, CallbackMask::ALL);
    let mut world = World::new();
    let entity = world.spawn();
    let script_slot = slot(entity, 30, CallbackMask::ALL);
    let mut store = ManagedScriptStore::new();
    store
        .insert(entity, script_type, ManagedScriptEntry::new(script_slot, Vec::new()), 0)
        .unwrap();
    world.insert_resource(store);
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type, true);
    let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
    index.upsert(
        DispatchAttachmentKey {
            key: DispatchIndexKey {
                entity,
                script_type_id: script_type,
            },
            attachment_identity: 30,
        },
        30,
        &script_slot,
        &map,
        true,
        true,
    );

    assert_eq!(
        index.handles_for_entity(&world, &world.resource::<ManagedScriptStore>(), entity, true),
        Some(vec![30])
    );
    acacia_scripting_core::managed_component::set_enabled(&mut world, entity, script_type, false).unwrap();
    index.set_enabled(
        DispatchIndexKey {
            entity,
            script_type_id: script_type,
        },
        false,
    );
    assert_eq!(
        index.handles_for_entity(&world, &world.resource::<ManagedScriptStore>(), entity, true),
        Some(Vec::new())
    );
    assert_eq!(
        index.handles_for_entity(&world, &world.resource::<ManagedScriptStore>(), entity, false,),
        Some(vec![30])
    );
    index.remove_entity(entity);
    assert!(index.is_empty());
    assert_eq!(
        index.handles_for_entity(&world, &world.resource::<ManagedScriptStore>(), entity, false,),
        None
    );
}

#[test]
fn phase_indexes_skip_unrelated_started_scripts() {
    let mut map = ScriptTypeMap::new();
    let update_type = ScriptTypeId::from_raw_unchecked(10);
    let fixed_type = ScriptTypeId::from_raw_unchecked(11);
    let late_type = ScriptTypeId::from_raw_unchecked(12);
    let idle_type = ScriptTypeId::from_raw_unchecked(13);
    register(&mut map, update_type, CallbackMask(CallbackMask::CB_UPDATE));
    register(&mut map, fixed_type, CallbackMask(CallbackMask::CB_FIXED));
    register(&mut map, late_type, CallbackMask(CallbackMask::CB_LATE));
    register(&mut map, idle_type, CallbackMask(0));
    let entity = Entity::new(4, 1);
    let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
    for (script_type_id, handle, mask) in [
        (update_type, 10, CallbackMask(CallbackMask::CB_UPDATE)),
        (fixed_type, 11, CallbackMask(CallbackMask::CB_FIXED)),
        (late_type, 12, CallbackMask(CallbackMask::CB_LATE)),
        (idle_type, 13, CallbackMask(0)),
    ] {
        index.upsert(
            DispatchAttachmentKey {
                key: DispatchIndexKey { entity, script_type_id },
                attachment_identity: handle,
            },
            handle,
            &slot(entity, handle, mask),
            &map,
            true,
            true,
        );
    }
    index.prepare_dispatch();

    assert_eq!(
        index.update_phase().map(|entry| entry.gc_handle).collect::<Vec<_>>(),
        vec![10]
    );
    assert_eq!(
        index
            .tick_phase(CallbackMask::CB_FIXED)
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![11]
    );
    assert_eq!(
        index
            .tick_phase(CallbackMask::CB_LATE)
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![12]
    );
}

#[test]
fn started_start_only_script_leaves_update_phase_index() {
    let script_type = ScriptTypeId::from_raw_unchecked(14);
    let mask = CallbackMask(CallbackMask::CB_START);
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, mask);
    let entity = Entity::new(14, 1);
    let mut script_slot = slot(entity, 14, mask);
    script_slot.started = 0;
    let key = DispatchIndexKey {
        entity,
        script_type_id: script_type,
    };
    let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
    index.upsert(
        DispatchAttachmentKey {
            key,
            attachment_identity: 14,
        },
        14,
        &script_slot,
        &map,
        true,
        true,
    );
    index.prepare_dispatch();

    assert_eq!(index.update_phase().count(), 1);

    index.mark_started(&[DispatchAttachmentKey {
        key,
        attachment_identity: 14,
    }]);
    index.prepare_dispatch();

    assert_eq!(index.update_phase().count(), 0);
}

#[test]
fn an_enable_bit_cleared_in_the_world_reaches_only_the_script_type_it_belongs_to() {
    let first = ScriptTypeId::from_raw_unchecked(31);
    let second = ScriptTypeId::from_raw_unchecked(32);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let alone = world.spawn();
    let both = world.spawn();
    let mut map = ScriptTypeMap::new();
    register(&mut map, first, mask);
    register(&mut map, second, mask);
    world.insert_resource(map);
    let scripts = [(alone, first, 1), (both, first, 2), (both, second, 3)];
    let mut store = ManagedScriptStore::new();
    for (entity, script_type, handle) in scripts {
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(slot(entity, handle, mask), Vec::new()),
                0,
            )
            .unwrap();
        store.set_lifecycle_active(entity, script_type, true).unwrap();
    }
    world.insert_resource(store);
    for (entity, script_type, _) in scripts {
        acacia_scripting_core::managed_component::attach(&mut world, entity, script_type, true);
    }
    assert!(ensure_dispatch_index(&mut world));
    assert!(refresh_indexed_phase_activity(&mut world));
    let enabled = |world: &World| {
        let mut enabled = world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .map(|entry| (entry.gc_handle, entry.enabled))
            .collect::<Vec<_>>();
        enabled.sort_unstable();
        enabled
    };
    assert_eq!(enabled(&world), vec![(1, 1), (2, 1), (3, 1)]);

    let component = acacia_scripting_core::managed_component::component_id(&world, second).unwrap();
    assert!(world.set_instance_enabled_by_id(both, component, 0, false));
    assert!(refresh_indexed_phase_activity(&mut world));

    assert_eq!(enabled(&world), vec![(1, 1), (2, 1), (3, 0)]);
}
