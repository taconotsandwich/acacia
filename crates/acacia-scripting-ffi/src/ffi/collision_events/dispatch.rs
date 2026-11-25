use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::dispatch::ScriptDispatcher;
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
    handles.sort_unstable_by_key(|(execution_order, registration_index, _)| {
        (*execution_order, *registration_index)
    });
    handles
        .into_iter()
        .map(|(_, _, gc_handle)| gc_handle)
        .collect()
}

#[derive(Clone, Copy, Default)]
pub struct CollisionDispatchHooks {
    pub collision_3d: Option<fn(&mut World)>,
    pub trigger_3d: Option<fn(&mut World)>,
    pub collision_2d: Option<fn(&mut World)>,
    pub trigger_2d: Option<fn(&mut World)>,
}

static DISPATCH: crate::package_hooks::Registry<CollisionDispatchHooks> =
    crate::package_hooks::Registry::new();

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
