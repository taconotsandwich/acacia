use super::*;

#[derive(Default)]
struct ScriptDispatchHooks {
    activity_installed: bool,
    #[cfg(test)]
    installation_count: u64,
}

impl Resource for ScriptDispatchHooks {}

#[cfg(test)]
pub(crate) fn hook_installation_count(world: &World) -> u64 {
    world
        .get_resource::<ScriptDispatchHooks>()
        .map_or(0, |hooks| hooks.installation_count)
}

fn install_dispatch_hooks(world: &mut World) {
    if world
        .get_resource::<ScriptDispatchHooks>()
        .is_some_and(|hooks| hooks.activity_installed)
    {
        return;
    }

    let mut hooks = world
        .remove_resource::<ScriptDispatchHooks>()
        .unwrap_or_default();

    for component_id in [
        ComponentTypeId::of::<Disabled>(),
        ComponentTypeId::of::<DisabledByParent>(),
    ] {
        world.on_add(
            component_id,
            ComponentHook {
                label: "script_dispatch_activity_added",
                callback: Arc::new(|world, entity| {
                    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
                        index.mark_activity_dirty(entity);
                    }
                }),
            },
        );
        world.on_remove(
            component_id,
            ComponentHook {
                label: "script_dispatch_activity_removed",
                callback: Arc::new(|world, entity| {
                    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
                        index.mark_activity_dirty(entity);
                    }
                }),
            },
        );
    }
    hooks.activity_installed = true;

    #[cfg(test)]
    {
        hooks.installation_count = hooks.installation_count.wrapping_add(1);
    }

    world.insert_resource(hooks);
}

pub(crate) fn ensure_dispatch_index(world: &mut World) -> bool {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.remove_resource::<ScriptDispatchIndex>();
        return false;
    }
    install_dispatch_hooks(world);
    if world.get_resource::<ScriptDispatchIndex>().is_none() {
        let index = ScriptDispatchIndex::rebuilt(world);
        world.insert_resource(index);
        return true;
    }
    let revision = world
        .get_resource::<ScriptTypeMap>()
        .expect("script type map checked above")
        .dispatch_revision();
    let revisions = ScriptDispatchIndex::store_revisions(world);
    let index = world.resource::<ScriptDispatchIndex>();
    if !index.observes_store_topology(revisions) {
        drop(index);
        let index = world
            .remove_resource::<ScriptDispatchIndex>()
            .expect("dispatch index was checked above")
            .rebuilt_after_store_change(world);
        world.insert_resource(index);
        return true;
    }
    let state_changed = !index.observes_store(world);
    if index.observed_type_revision == revision
        && !state_changed
        && !index.order_dirty
        && !index.phase_indexes_dirty
    {
        return true;
    }
    drop(index);
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    if state_changed {
        index.synchronize_dispatch_state(world);
    }
    if index.observed_type_revision != revision {
        index.synchronize_metadata(world);
    }
    index.prepare_dispatch();
    world.insert_resource(index);
    true
}

pub(crate) fn index_attached_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    revisions_before: ManagedScriptStoreRevisions,
) {
    let attachment_metadata = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| {
            store.get(entity, script_type_id).map(|entry| {
                (
                    entry.attachment_identity(),
                    entry.insertion_sequence(),
                    *entry.slot(),
                )
            })
        });
    let revisions_after = ScriptDispatchIndex::store_revisions(world);
    let Some(mut index) = world.remove_resource::<ScriptDispatchIndex>() else {
        return;
    };
    if attachment_metadata.is_some()
        && !index.accept_attachment_change(revisions_before, revisions_after)
    {
        world.insert_resource(index);
        return;
    }
    if let (Some((attachment_identity, insertion_sequence, slot)), Some(type_map)) =
        (attachment_metadata, world.get_resource::<ScriptTypeMap>())
    {
        // Metadata reconciliation may still be pending, but the current type map
        // already provides valid metadata for this new entry.
        index.upsert(
            DispatchIndexKey {
                entity,
                script_type_id,
            },
            attachment_identity,
            insertion_sequence,
            &slot,
            &type_map,
            world.is_active_in_hierarchy(entity),
        );
    }
    world.insert_resource(index);
}

pub(crate) fn refresh_indexed_phase_activity(world: &mut World) -> bool {
    let Some(mut index) = world.remove_resource::<ScriptDispatchIndex>() else {
        return false;
    };
    index.capture_activity_changes(world);
    index.refresh_phase_activity(world);
    index.prepare_dispatch();
    world.insert_resource(index);
    true
}

pub(crate) fn remove_indexed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    revisions_before: ManagedScriptStoreRevisions,
) {
    let revisions_after = ScriptDispatchIndex::store_revisions(world);
    let type_revision = world
        .get_resource::<ScriptTypeMap>()
        .map_or(0, |types| types.dispatch_revision());
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        if index.observed_type_revision != type_revision
            || !index.accept_topology_change(revisions_before, revisions_after)
        {
            return;
        }
        index.remove(DispatchIndexKey {
            entity,
            script_type_id,
        });
    }
}

pub(crate) fn remove_indexed_entity(
    world: &mut World,
    entity: Entity,
    revisions_before: ManagedScriptStoreRevisions,
) {
    let revisions_after = ScriptDispatchIndex::store_revisions(world);
    let type_revision = world
        .get_resource::<ScriptTypeMap>()
        .map_or(0, |types| types.dispatch_revision());
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        if index.observed_type_revision != type_revision
            || !index.accept_topology_change(revisions_before, revisions_after)
        {
            return;
        }
        index.remove_entity(entity);
    }
}

pub(crate) fn set_indexed_enabled(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    enabled: bool,
    revisions_before: ManagedScriptStoreRevisions,
) {
    let revisions_after = ScriptDispatchIndex::store_revisions(world);
    let type_revision = world
        .get_resource::<ScriptTypeMap>()
        .map_or(0, |types| types.dispatch_revision());
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        if index.observed_type_revision != type_revision
            || !index.accept_state_change(revisions_before, revisions_after)
        {
            return;
        }
        index.set_enabled(
            DispatchIndexKey {
                entity,
                script_type_id,
            },
            enabled,
        );
    }
}

pub(crate) fn indexed_handles_for_entity(
    world: &World,
    entity: Entity,
    enabled_only: bool,
) -> Option<Vec<u64>> {
    if super::super::teardown::is_entity_retiring(world, entity) {
        return Some(Vec::new());
    }
    world
        .get_resource::<ScriptDispatchIndex>()
        .and_then(|index| {
            let type_revision = world
                .get_resource::<ScriptTypeMap>()
                .map_or(0, |types| types.dispatch_revision());
            if index.observed_type_revision != type_revision || !index.observes_store(world) {
                return None;
            }
            let Some(store) = world.get_resource::<ManagedScriptStore>() else {
                return Some(Vec::new());
            };
            Some(
                index
                    .handles_for_entity(world, &store, entity, enabled_only)
                    .unwrap_or_default(),
            )
        })
}
