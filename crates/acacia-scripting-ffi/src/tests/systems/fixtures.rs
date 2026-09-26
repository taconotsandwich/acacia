use super::*;

// ---------------------------------------------------------------------------
// World setup helpers.
// ---------------------------------------------------------------------------

pub(super) fn entity_bits(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

pub(super) fn register_script_type(
    world: &mut World,
    script_type_id: ScriptTypeId,
    name: &str,
    mask: CallbackMask,
) {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    world.resource_mut::<ScriptTypeMap>().register(
        script_type_id,
        name.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        mask,
    );
}

pub(super) fn add_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
    started: bool,
    enabled: bool,
) {
    let bits = entity_bits(entity);
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), bits, mask);
    slot.started = if started { 1 } else { 0 };

    let fixed_size = world
        .resource::<ScriptTypeMap>()
        .field_blob_size(script_type_id);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![0; fixed_size]),
            fixed_size,
        )
        .expect("script storage must be unique");
    acacia_scripting_core::managed_component::attach(world, entity, script_type_id, enabled);
    let active = enabled && world.is_active_in_hierarchy(entity);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, script_type_id, active);
}

pub(super) fn attach_indexed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
) {
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits(entity), mask);
    slot.started = 1;

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("hot-attached script storage");
    acacia_scripting_core::managed_component::attach(world, entity, script_type_id, true);
    let active = world.is_active_in_hierarchy(entity);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, script_type_id, active);
    index_attached_script(world, entity, script_type_id, revisions_before);
}

pub(super) fn is_script_started(
    world: &World,
    entity: Entity,
    script_type_id: ScriptTypeId,
) -> bool {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, script_type_id)
        .is_some_and(|entry| entry.slot().started != 0)
}

pub(super) fn setup_world_with_dispatcher() -> World {
    install_counting_hooks();
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(mock_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        run_script_dispatch_scope_dyn,
    ));
    world
}
