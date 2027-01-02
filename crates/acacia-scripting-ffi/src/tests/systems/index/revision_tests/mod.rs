use acacia_core::engine::EntityBits;
use acacia_ecs::Disabled;
use acacia_script_fields::reference_table::GCHandle;
use acacia_scripting_core::ManagedScriptEntry;

use super::*;

const LAYOUT_FINGERPRINT: u64 = 0x8ee7_c751_4d9b_fa62;

fn register(map: &mut ScriptTypeMap, script_type_id: ScriptTypeId, mask: CallbackMask) {
    map.register(
        script_type_id,
        format!("RevisionScript{}", script_type_id.value()),
        LAYOUT_FINGERPRINT,
        mask,
    );
}

fn slot(entity: Entity, handle: u64, mask: CallbackMask, started: bool) -> ScriptSlot {
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut slot = ScriptSlot::new(GCHandle(handle), entity_bits, mask);
    slot.started = u8::from(started);
    slot
}

fn empty_world(script_type_id: ScriptTypeId, mask: CallbackMask) -> World {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type_id, mask);
    world.insert_resource(map);
    world.insert_resource(ManagedScriptStore::new());
    assert!(ensure_dispatch_index(&mut world));
    world
}

fn world_with_script(
    script_type_id: ScriptTypeId,
    mask: CallbackMask,
    handle: u64,
    started: bool,
) -> (World, Entity, u64) {
    let mut world = empty_world(script_type_id, mask);
    let entity = world.spawn();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot(entity, handle, mask, started), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    assert!(ensure_dispatch_index(&mut world));
    let identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .unwrap()
        .attachment_identity();
    (world, entity, identity)
}

#[test]
fn ensure_repairs_unpaired_insert_and_remove() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = empty_world(script_type_id, mask);
    let entity = world.spawn();
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();

    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot(entity, 11, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(
        index.ordered().map(|entry| entry.gc_handle).collect::<Vec<_>>(),
        vec![11]
    );
    assert_eq!(index.rebuild_count(), rebuilds + 1);
    drop(index);

    world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id)
        .unwrap();
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 1);
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert!(index.is_empty());
    assert_eq!(index.rebuild_count(), rebuilds + 2);
}

#[test]
fn ensure_repairs_unpaired_attachment_replacement() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(2);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let (mut world, entity, original_identity) = world_with_script(script_type_id, mask, 21, true);
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();

    let replacement = slot(entity, 22, mask, true);
    let mut store = world.resource_mut::<ManagedScriptStore>();
    store.neutralize(entity, script_type_id).unwrap();
    assert!(store.adopt_neutralized(entity, script_type_id, replacement, 0).unwrap());
    let replacement_identity = store.get(entity, script_type_id).unwrap().attachment_identity();
    assert_ne!(replacement_identity, original_identity);

    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    let replacement = index.ordered().next().unwrap();
    assert_eq!(replacement.gc_handle, 22);
    assert_eq!(replacement.attachment_identity, replacement_identity);
    assert_eq!(index.rebuild_count(), rebuilds + 1);
}

#[test]
fn ensure_refreshes_unpaired_enabled_and_started_state_without_rebuild() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(3);
    let mask = CallbackMask(CallbackMask::CB_START);
    let (mut world, entity, identity) = world_with_script(script_type_id, mask, 31, false);
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();
    assert_eq!(world.resource::<ScriptDispatchIndex>().update_phase().count(), 1);

    assert_eq!(
        acacia_scripting_core::managed_component::set_enabled(&mut world, entity, script_type_id, false),
        Some(true)
    );
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.ordered().next().unwrap().enabled, 0);
    assert_eq!(index.rebuild_count(), rebuilds);
    drop(index);

    assert!(
        world
            .resource_mut::<ManagedScriptStore>()
            .mark_started(entity, script_type_id, identity,)
    );
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.ordered().next().unwrap().started, 1);
    assert_eq!(index.update_phase().count(), 0);
    assert_eq!(index.rebuild_count(), rebuilds);
}

#[test]
fn replacement_store_with_equal_local_counters_forces_rebuild() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(4);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let (mut world, entity, _) = world_with_script(script_type_id, mask, 41, true);
    let original_revisions = world.resource::<ManagedScriptStore>().revisions();
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();

    let mut replacement = ManagedScriptStore::new();
    replacement
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot(entity, 42, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    let replacement_revisions = replacement.revisions();
    assert_ne!(replacement_revisions.instance(), original_revisions.instance());
    assert_eq!(replacement_revisions.topology(), original_revisions.topology());
    assert_eq!(
        replacement_revisions.dispatch_state(),
        original_revisions.dispatch_state()
    );
    world.insert_resource(replacement);

    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.ordered().next().unwrap().gc_handle, 42);
    assert_eq!(index.rebuild_count(), rebuilds + 1);
}

#[test]
fn missed_mutation_cannot_be_hidden_by_later_paired_mutation() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(5);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = empty_world(script_type_id, mask);
    let missed = world.spawn();
    let paired = world.spawn();

    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            missed,
            script_type_id,
            ManagedScriptEntry::new(slot(missed, 51, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, missed, script_type_id, true);
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            paired,
            script_type_id,
            ManagedScriptEntry::new(slot(paired, 52, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, paired, script_type_id, true);
    index_attached_script(&mut world, paired, script_type_id, revisions_before);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(
        world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![51, 52]
    );
}

#[test]
fn paired_hot_mutations_acknowledge_exact_revisions_without_rebuild() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(6);
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
    let mut world = empty_world(script_type_id, mask);
    let entity = world.spawn();
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot(entity, 61, mask, false), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    index_attached_script(&mut world, entity, script_type_id, revisions_before);
    assert_eq!(
        world.resource::<ScriptDispatchIndex>().observed_store_revisions(),
        world.resource::<ManagedScriptStore>().revisions()
    );

    let identity = world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .unwrap()
        .attachment_identity();
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    acacia_scripting_core::managed_component::set_enabled(&mut world, entity, script_type_id, false).unwrap();
    set_indexed_enabled(&mut world, entity, script_type_id, false, revisions_before);

    crate::systems::batch::mark_started(
        &mut world,
        &[DispatchAttachmentKey {
            key: DispatchIndexKey { entity, script_type_id },
            attachment_identity: identity,
        }],
    );
    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(world.resource::<ScriptDispatchIndex>().rebuild_count(), rebuilds);

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id)
        .unwrap();
    remove_indexed_script(&mut world, entity, script_type_id, revisions_before);
    assert!(ensure_dispatch_index(&mut world));
    let index = world.resource::<ScriptDispatchIndex>();
    assert!(index.is_empty());
    assert_eq!(index.rebuild_count(), rebuilds);
    assert_eq!(
        index.observed_store_revisions(),
        world.resource::<ManagedScriptStore>().revisions()
    );
}

#[test]
fn no_op_state_mutations_and_repeated_ensure_are_steady() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(7);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let (mut world, entity, identity) = world_with_script(script_type_id, mask, 71, true);
    let revisions = world.resource::<ManagedScriptStore>().revisions();
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();
    let metadata_syncs = world.resource::<ScriptDispatchIndex>().metadata_sync_count();
    let derived_rebuilds = world.resource::<ScriptDispatchIndex>().derived_rebuild_count;

    assert_eq!(
        acacia_scripting_core::managed_component::set_enabled(&mut world, entity, script_type_id, true),
        Some(true)
    );
    assert!(
        !world
            .resource_mut::<ManagedScriptStore>()
            .mark_started(entity, script_type_id, identity,)
    );
    assert_eq!(world.resource::<ManagedScriptStore>().revisions(), revisions);

    for _ in 0..1_024 {
        assert!(ensure_dispatch_index(&mut world));
    }
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.rebuild_count(), rebuilds);
    assert_eq!(index.metadata_sync_count(), metadata_syncs);
    assert_eq!(index.derived_rebuild_count, derived_rebuilds);
}

#[test]
fn cloned_destination_replacement_drops_stale_live_dispatch_entry() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(8);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = empty_world(script_type_id, mask);
    let source = world.spawn();
    let destination = world.spawn();
    let mut store = world.resource_mut::<ManagedScriptStore>();
    store
        .insert(
            source,
            script_type_id,
            ManagedScriptEntry::new(slot(source, 81, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    store
        .insert(
            destination,
            script_type_id,
            ManagedScriptEntry::new(slot(destination, 82, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 2);

    world
        .resource_mut::<ManagedScriptStore>()
        .clone_entity_storage(source, destination);
    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(
        world
            .resource::<ScriptDispatchIndex>()
            .ordered()
            .map(|entry| entry.gc_handle)
            .collect::<Vec<_>>(),
        vec![81]
    );
}

#[test]
fn an_index_built_before_any_store_adopts_the_first_paired_attachment() {
    let script_type_id = ScriptTypeId::from_raw_unchecked(9);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    let mut map = ScriptTypeMap::new();
    register(&mut map, script_type_id, mask);
    world.insert_resource(map);
    assert!(ensure_dispatch_index(&mut world));
    let rebuilds = world.resource::<ScriptDispatchIndex>().rebuild_count();
    assert_eq!(
        world.resource::<ScriptDispatchIndex>().observed_store_revisions(),
        ManagedScriptStoreRevisions::default()
    );

    world.insert_resource(ManagedScriptStore::new());
    let entity = world.spawn();
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot(entity, 91, mask, true), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
    index_attached_script(&mut world, entity, script_type_id, revisions_before);
    let index = world.resource::<ScriptDispatchIndex>();
    assert_eq!(index.len(), 1);
    assert_eq!(
        index.observed_store_revisions(),
        world.resource::<ManagedScriptStore>().revisions()
    );
    drop(index);

    assert!(ensure_dispatch_index(&mut world));
    assert_eq!(world.resource::<ScriptDispatchIndex>().rebuild_count(), rebuilds);
}
