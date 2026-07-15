use acacia_scripting_core::script_host::GCHandle;
use acacia_scripting_core::ManagedScriptEntry;

use super::*;

const LAYOUT_FINGERPRINT: u64 = 0x2c9e_4971_a62f_8d10;

fn register(map: &mut ScriptTypeMap, script_type_id: ScriptTypeId, mask: CallbackMask) {
    map.register(
        script_type_id,
        format!("Script{}", script_type_id.0),
        LAYOUT_FINGERPRINT,
        mask,
    );
}

fn slot(entity: Entity, gc_handle: u64, mask: CallbackMask) -> ScriptSlot {
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
    slot.started = 1;
    slot
}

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
        entity_b,
        type_b,
        20,
        20,
        &slot(entity_b, 20, CallbackMask::ALL),
        &map,
        true,
    );
    index.upsert(
        entity_a,
        type_a,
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
        entity_a,
        type_a,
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

#[test]
fn delayed_placeholder_adoption_keeps_store_order_after_rebuild() {
    let script_type = ScriptTypeId(22);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let early = world.spawn();
    let late = world.spawn();

    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, mask);
    world.insert_resource(map);

    let placeholder = slot(early, 0, mask);
    let late_slot = slot(late, 20, mask);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            early,
            script_type,
            ManagedScriptEntry::new(placeholder, Vec::new()),
            0,
        )
        .unwrap();
    store
        .insert(
            late,
            script_type,
            ManagedScriptEntry::new(late_slot, Vec::new()),
            0,
        )
        .unwrap();
    world.insert_resource(store);

    assert!(ensure_dispatch_index(&mut world));
    let adopted = slot(early, 10, mask);
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(early, script_type, adopted, 0)
        .unwrap());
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
    let script_type = ScriptTypeId(3);
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type, CallbackMask::ALL);
    let mut world = World::new();
    let entity = world.spawn();
    let script_slot = slot(entity, 30, CallbackMask::ALL);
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
    let mut index = ScriptDispatchIndex::empty(map.dispatch_revision());
    index.upsert(entity, script_type, 30, 30, &script_slot, &map, true);

    assert_eq!(
        index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, true),
        Some(vec![30])
    );
    world
        .resource_mut::<ManagedScriptStore>()
        .set_enabled(entity, script_type, false)
        .unwrap();
    index.set_enabled(
        DispatchIndexKey {
            entity,
            script_type_id: script_type,
        },
        false,
    );
    assert_eq!(
        index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, true),
        Some(Vec::new())
    );
    assert_eq!(
        index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, false),
        Some(vec![30])
    );
    index.remove_entity(entity);
    assert!(index.is_empty());
    assert_eq!(
        index.handles_for_entity(world.resource::<ManagedScriptStore>(), entity, false),
        None
    );
}

#[test]
fn phase_indexes_skip_unrelated_started_scripts() {
    let mut map = ScriptTypeMap::new();
    let update_type = ScriptTypeId(10);
    let fixed_type = ScriptTypeId(11);
    let late_type = ScriptTypeId(12);
    let idle_type = ScriptTypeId(13);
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
            entity,
            script_type_id,
            handle,
            handle,
            &slot(entity, handle, mask),
            &map,
            true,
        );
    }
    index.prepare_dispatch();

    assert_eq!(
        index
            .update_phase()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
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
    let script_type = ScriptTypeId(14);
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
    index.upsert(entity, script_type, 14, 14, &script_slot, &map, true);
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
fn hot_attach_and_remove_thousands_rebuilds_dense_order_once_per_wave() {
    const SCRIPT_COUNT: usize = 4_096;

    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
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
        index_attached_script(&mut world, entity, script_type, revisions_before);
        entities.push(entity);
    }

    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), SCRIPT_COUNT);
    assert_eq!(index.derived_rebuild_count, initial_rebuilds);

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
    for entity in entities {
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        assert!(world
            .resource_mut::<ManagedScriptStore>()
            .remove(entity, script_type)
            .is_some());
        remove_indexed_script(&mut world, entity, script_type, revisions_before);
    }
    let index = world.resource::<ScriptDispatchIndex>();
    assert!(index.is_empty());
    assert_eq!(index.derived_rebuild_count, prepared_rebuilds);

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(
        world
            .resource::<ScriptDispatchIndex>()
            .derived_rebuild_count,
        prepared_rebuilds + 1
    );
}

#[test]
fn activity_and_slot_hooks_update_only_the_affected_entity() {
    let script_type = ScriptTypeId(20);
    let mut map = ScriptTypeMap::new();
    register(
        &mut map,
        script_type,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE),
    );
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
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
    world.add_component(entity, DisabledByParent(false));
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(&world);
    transitions.clear();
    index.collect_active_transitions(&world, &mut transitions);
    assert!(index.phase_activity_dirty.is_empty());
    assert!(index.transition_activity_dirty.is_empty());
    world.insert_resource(index);

    world
        .get_component_mut::<DisabledByParent>(entity)
        .expect("stable inherited activity state")
        .0 = true;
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
    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type)
        .is_some());
    remove_indexed_script(&mut world, entity, script_type, revisions_before);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
}
