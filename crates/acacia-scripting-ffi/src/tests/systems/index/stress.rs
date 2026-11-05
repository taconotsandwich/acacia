use super::*;

#[test]
fn hot_attach_and_remove_thousands_rebuilds_dense_order_once_per_wave() {
    const SCRIPT_COUNT: usize = 4_096;

    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ManagedScriptStore::new());
    assert!(ensure_dispatch_index(&mut world));
    let initial_rebuilds = world
        .resource::<ScriptDispatchIndex>()
        .derived_rebuild_count;

    let script_type = ScriptTypeId(15);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    register(world.resource_mut::<ScriptTypeMap>(), script_type, mask);

    let mut entities = Vec::with_capacity(SCRIPT_COUNT);
    for index in 0..SCRIPT_COUNT {
        let entity = world.spawn();
        let handle = u64::try_from(index).expect("stress handle") + 1;
        let script_slot = slot(entity, handle, mask);
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(script_slot, Vec::new()),
                0,
            )
            .unwrap();
        acacia_scripting_core::managed_component::attach(&mut world, entity, script_type, true);
        index_attached_script(&mut world, entity, script_type, revisions_before);
        entities.push(entity);
    }

    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), SCRIPT_COUNT);
    assert_eq!(index.derived_rebuild_count, initial_rebuilds);
    drop(index);

    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.derived_rebuild_count, initial_rebuilds + 1);
    assert_eq!(
        index
            .update_phase()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        (1..=u64::try_from(SCRIPT_COUNT).expect("stress count")).collect::<Vec<_>>()
    );

    let prepared_rebuilds = index.derived_rebuild_count;
    drop(index);
    for entity in entities {
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        assert!(
            world
                .resource_mut::<ManagedScriptStore>()
                .remove(entity, script_type)
                .is_some()
        );
        remove_indexed_script(&mut world, entity, script_type, revisions_before);
    }
    let index = world.resource::<ScriptDispatchIndex>();
    assert!(index.is_empty());
    assert_eq!(index.derived_rebuild_count, prepared_rebuilds);
    drop(index);

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(
        world
            .resource::<ScriptDispatchIndex>()
            .derived_rebuild_count,
        prepared_rebuilds + 1
    );
}

#[test]
fn activity_and_slot_changes_update_only_the_affected_entity() {
    let script_type = ScriptTypeId(20);
    let mut map = ScriptTypeMap::new();
    register(
        &mut map,
        script_type,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE),
    );
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entity = world.spawn();
    let script_slot = slot(
        entity,
        20,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE),
    );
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
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type, true);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, script_type, true)
        .unwrap();
    world.insert_resource(map);
    assert!(ensure_dispatch_index(&mut world));
    let attachment_identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type)
        .unwrap()
        .attachment_identity();

    world.set_active(entity, false);
    assert!(refresh_indexed_phase_activity(&mut world));
    assert!(
        !world
            .resource::<ScriptDispatchIndex>()
            .update_phase()
            .next()
            .expect("indexed script")
            .phase_active_in_hierarchy
    );
    let mut transitions = Vec::new();
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.collect_active_transitions(&world, &mut transitions);
    world.insert_resource(index);
    assert_eq!(
        transitions,
        vec![(
            DispatchAttachmentKey {
                key: DispatchIndexKey {
                    entity,
                    script_type_id: script_type,
                },
                attachment_identity,
            },
            20,
            script_slot.entity_bits,
            20,
            script_slot.callback_mask,
            false
        )]
    );

    world.set_active(entity, true);
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(&world);
    transitions.clear();
    index.collect_active_transitions(&world, &mut transitions);
    world.insert_resource(index);
    // Parenting under an active node moves the row without changing activity.
    let parent = world.spawn();
    world.set_parent(entity, parent);
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(&world);
    transitions.clear();
    index.collect_active_transitions(&world, &mut transitions);
    assert!(index.phase_activity_dirty.is_empty());
    assert!(index.transition_activity_dirty.is_empty());
    world.insert_resource(index);

    world.set_active(parent, false);
    assert!(refresh_indexed_phase_activity(&mut world));
    assert!(
        !world
            .resource::<ScriptDispatchIndex>()
            .update_phase()
            .next()
            .expect("indexed script")
            .phase_active_in_hierarchy
    );

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    assert!(
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(entity, script_type)
            .is_some()
    );
    remove_indexed_script(&mut world, entity, script_type, revisions_before);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
}
