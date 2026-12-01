use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::managed_dispatch::{DispatchCollisionBatchEntry, DispatchControlBatch, dispatch_controls};
use acacia_scripting_core::script_packet::DispatchTriggerEntry;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

pub fn entity_bits(entity: Entity) -> u64 {
    (entity.generation() as u64) << 32 | entity.index() as u64
}

pub fn has_managed_dispatch(world: &World) -> bool {
    world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
        .is_some()
}

pub fn enabled_script_handles(world: &mut World, entity: Entity) -> Vec<u64> {
    if !world.is_alive(entity) {
        return Vec::new();
    }
    if let Some(handles) = crate::systems::indexed_handles_for_entity(world, entity, true) {
        return handles;
    }
    let (Some(type_map), Some(store)) = (
        world.get_resource::<ScriptTypeMap>(),
        world.get_resource::<ManagedScriptStore>(),
    ) else {
        return Vec::new();
    };

    let mut handles = type_map
        .iter_script_types()
        .enumerate()
        .filter_map(|(registration_index, script_type_id)| {
            let entry = store.get(entity, *script_type_id)?;
            let slot = entry.slot();
            (acacia_scripting_core::managed_component::is_enabled(world, entity, *script_type_id)
                && slot.gc_handle != 0)
                .then_some((
                    type_map.execution_order(*script_type_id),
                    registration_index,
                    slot.gc_handle,
                ))
        })
        .collect::<Vec<_>>();
    handles.sort_unstable_by_key(|(execution_order, registration_index, _)| (*execution_order, *registration_index));
    handles.into_iter().map(|(_, _, gc_handle)| gc_handle).collect()
}

#[derive(Clone, Copy, Default)]
pub struct CollisionDispatchHooks {
    pub collision_3d: Option<fn(&mut World)>,
    pub trigger_3d: Option<fn(&mut World)>,
    pub collision_2d: Option<fn(&mut World)>,
    pub trigger_2d: Option<fn(&mut World)>,
}

static DISPATCH: crate::package_hooks::Registry<CollisionDispatchHooks> = crate::package_hooks::Registry::new();

pub fn register_collision_dispatch<Owner: 'static>(hooks: CollisionDispatchHooks) {
    DISPATCH.register::<Owner>(hooks);
}

pub(crate) fn has_registered_dispatch() -> bool {
    !DISPATCH.callbacks().is_empty()
}

pub fn dispatch_collision_events_2d(world: &mut World) {
    for hook in DISPATCH.callbacks() {
        if let Some(callback) = hook.collision_2d {
            callback(world);
        }
    }
}

pub fn dispatch_collision_events_3d(world: &mut World) {
    for hook in DISPATCH.callbacks() {
        if let Some(callback) = hook.collision_3d {
            callback(world);
        }
    }
}

pub fn dispatch_trigger_events_2d(world: &mut World) {
    for hook in DISPATCH.callbacks() {
        if let Some(callback) = hook.trigger_2d {
            callback(world);
        }
    }
}

pub fn dispatch_trigger_events_3d(world: &mut World) {
    for hook in DISPATCH.callbacks() {
        if let Some(callback) = hook.trigger_3d {
            callback(world);
        }
    }
}

/// Collects and dispatches physics collision events to enabled managed scripts
/// attached to either entity in each contact pair.
pub fn dispatch_collision_batch<E, C: Clone>(
    world: &mut World,
    collect: impl FnOnce(&World) -> Option<Vec<E>>,
    convert_contacts: impl Fn(&E) -> Vec<C>,
    event_info: impl Fn(&E) -> (Entity, Entity, u8, f32, f32),
    make_batch: impl FnOnce(Vec<DispatchCollisionBatchEntry>, Vec<C>) -> DispatchControlBatch,
) {
    if !has_managed_dispatch(world) {
        return;
    }
    let Some(events) = collect(world) else {
        return;
    };
    let mut entries = Vec::new();
    let mut contacts = Vec::new();
    for event in &events {
        let event_contacts = convert_contacts(event);
        let contacts_count = u32::try_from(event_contacts.len()).expect("contact count exceeds u32");
        let (entity_a, entity_b, kind, impulse0, impulse1) = event_info(event);
        let entity_a_bits = entity_bits(entity_a);
        let entity_b_bits = entity_bits(entity_b);
        for (entity, self_bits, other_bits) in [
            (entity_a, entity_a_bits, entity_b_bits),
            (entity_b, entity_b_bits, entity_a_bits),
        ] {
            for gc_handle in enabled_script_handles(world, entity) {
                entries.push(DispatchCollisionBatchEntry {
                    gc_handle,
                    entity_bits: self_bits,
                    other_entity_bits: other_bits,
                    contacts_count,
                    impulse0,
                    impulse1,
                    kind,
                });
                contacts.extend(event_contacts.iter().cloned());
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(world, &[make_batch(entries, contacts)]);
}

/// Collects and dispatches physics trigger events to enabled managed scripts
/// attached to either entity in each overlap pair.
pub fn dispatch_trigger_batch<E>(
    world: &mut World,
    collect: impl FnOnce(&World) -> Option<Vec<E>>,
    event_info: impl Fn(&E) -> (Entity, Entity, u8),
    make_batch: impl FnOnce(Vec<DispatchTriggerEntry>) -> DispatchControlBatch,
) {
    if !has_managed_dispatch(world) {
        return;
    }
    let Some(events) = collect(world) else {
        return;
    };
    let mut entries = Vec::new();
    for event in &events {
        let (entity_a, entity_b, kind) = event_info(event);
        let entity_a_bits = entity_bits(entity_a);
        let entity_b_bits = entity_bits(entity_b);
        for (entity, self_bits, other_bits) in [
            (entity_a, entity_a_bits, entity_b_bits),
            (entity_b, entity_b_bits, entity_a_bits),
        ] {
            entries.extend(
                enabled_script_handles(world, entity)
                    .into_iter()
                    .map(|gc_handle| DispatchTriggerEntry {
                        gc_handle,
                        entity_bits: self_bits,
                        other_entity_bits: other_bits,
                        kind,
                    }),
            );
        }
    }
    if entries.is_empty() {
        return;
    }
    dispatch_controls(world, &[make_batch(entries)]);
}
