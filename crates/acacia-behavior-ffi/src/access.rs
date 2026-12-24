use acacia_behavior::{
    BehaviorInstance, BehaviorInstanceId, BehaviorOwner, BehaviorRuntimeSet, BehaviorVm, ReleasedOwner,
};
use acacia_core::Entity;
use acacia_ecs::{ComponentRowMut, ComponentTypeId, World, WorldAccess};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_teardown::is_script_attachment_retiring;
use acacia_scripting_core::{FfiEntity, ManagedScriptStore, StatusCode};

use super::tasks::task_world;

pub(super) fn owner(entity: FfiEntity, script_type_id: u64, attachment_identity: u64) -> BehaviorOwner {
    BehaviorOwner::new(Entity::from(entity), script_type_id, attachment_identity)
}

/// The behavior set on `entity`, borrowed through its column so the world
/// stays shared with the native tasks its brains run.
pub(super) fn runtime_set(world: &World, entity: Entity) -> Option<ComponentRowMut<'_>> {
    WorldAccess::from_shared(world)
        .component_row_mut_by_id_unasserted(entity, ComponentTypeId::of::<BehaviorRuntimeSet>())
}

pub(super) fn invalid_handle(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidHandle
}

pub(super) fn validate_live_owner(world: &World, owner: BehaviorOwner) -> Result<(), StatusCode> {
    if !world.is_alive(owner.entity) {
        set_last_error("behavior owner entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if acacia_scripting_core::script_teardown::is_entity_retiring(world, owner.entity) {
        set_last_error("behavior owner entity is retiring");
        return Err(StatusCode::EntityDead);
    }
    if owner.attachment_identity == 0 {
        return Err(invalid_handle("behavior owner attachment identity is invalid"));
    }

    let script_type_id = ScriptTypeId::from_raw_unchecked(owner.script_type_id);
    if acacia_scripting_ffi::systems::is_script_retiring(world, owner.entity, script_type_id)
        || is_script_attachment_retiring(world, owner.entity, script_type_id, owner.attachment_identity)
    {
        return Err(invalid_handle("behavior owner attachment is retiring"));
    }

    let store = world.get_resource::<ManagedScriptStore>();
    let Some(entry) = store
        .as_deref()
        .and_then(|store| store.get(owner.entity, script_type_id))
        .filter(|entry| entry.slot().gc_handle != 0)
    else {
        return Err(invalid_handle("behavior owner attachment is not live"));
    };
    if entry.attachment_identity() != owner.attachment_identity {
        return Err(invalid_handle("behavior owner attachment identity is stale"));
    }
    Ok(())
}

pub(super) fn with_bound_world<T>(operation: impl FnOnce(&World) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    read_world(operation).unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

pub(super) fn with_bound_world_mut<T>(
    operation: impl FnOnce(&mut World) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    write_world(operation).unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

pub(super) fn with_instance<T>(
    owner: BehaviorOwner,
    handle: u64,
    operation: impl FnOnce(&BehaviorVm) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    with_bound_world(|world| {
        validate_live_owner(world, owner)?;
        let instances = world.get_component::<BehaviorRuntimeSet>(owner.entity);
        let Some(instance) = instances
            .as_deref()
            .and_then(|set| set.get(BehaviorInstanceId::from_bits(handle)))
        else {
            return Err(invalid_handle("behavior instance handle is stale"));
        };
        if instance.owner() != owner {
            return Err(invalid_handle("behavior instance owner does not match"));
        }
        operation(instance.vm())
    })
}

/// Runs `operation` on the instance `handle` names, with the world its
/// native tasks run against.
pub(super) fn with_instance_mut<T>(
    owner: BehaviorOwner,
    handle: u64,
    operation: impl FnOnce(&mut BehaviorInstance, &World) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    with_bound_world_mut(|world| {
        validate_live_owner(world, owner)?;
        let world = &*world;
        let mut set = runtime_set(world, owner.entity);
        let Some(instance) = set
            .as_mut()
            .and_then(|row| row.typed_mut::<BehaviorRuntimeSet>())
            .and_then(|set| set.get_mut(BehaviorInstanceId::from_bits(handle)))
        else {
            return Err(invalid_handle("behavior instance handle is stale"));
        };
        if instance.owner() != owner {
            return Err(invalid_handle("behavior instance owner does not match"));
        }
        operation(instance, world)
    })
}

pub(crate) fn remove_owner_instances(world: &mut World, owner: BehaviorOwner) -> ReleasedOwner {
    let (removed, remove_component) = {
        let mut row = runtime_set(world, owner.entity);
        let Some(set) = row.as_mut().and_then(|row| row.typed_mut::<BehaviorRuntimeSet>()) else {
            return ReleasedOwner::default();
        };
        let removed = set.remove_owner(owner, &task_world(world));
        (removed, set.is_empty())
    };
    if remove_component {
        world.remove_component::<BehaviorRuntimeSet>(owner.entity);
    }
    removed
}
