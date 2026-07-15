use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial;
use acacia_scripting_core::script_fatal::{EngineAccessFatal, EngineAccessViolation};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::DispatchLifecycleEntry;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ManagedScriptStore, StatusCode};

use crate::lifecycle_graph::dispatch_lifecycle_teardown;

#[cfg(test)]
mod tests;

struct DetachPlan {
    entity: Entity,
    script_type_id: ScriptTypeId,
    entry: DispatchLifecycleEntry,
    was_lifecycle_active: bool,
    remove_native_fields: bool,
}

#[no_mangle]
pub extern "C" fn acacia_script_detach(entity: FfiEntity, type_id: FfiScriptTypeId) -> StatusCode {
    tracing::trace!(
        "acacia_script_detach called entity={:?} type_id={:?}",
        entity,
        type_id
    );
    detach_from_bound_world(entity, type_id, true)
}

pub unsafe fn acacia_script_detach_for_reload_from_world(
    world: *mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    if world.is_null() {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    }
    detach_from_world(unsafe { &mut *world }, entity, type_id, false)
}

fn detach_from_bound_world(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> StatusCode {
    let (world, plan) = match with_world_mut(|world| {
        prepare_detach(world, entity, type_id, remove_native_fields)
            .map(|plan| (world as *mut World, plan))
    }) {
        Some(Ok(result)) => result,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };
    finish_detach(unsafe { &mut *world }, plan)
}

fn detach_from_world(
    world: &mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> StatusCode {
    let plan = match prepare_detach(world, entity, type_id, remove_native_fields) {
        Ok(plan) => plan,
        Err(status) => return status,
    };
    finish_detach(world, plan)
}

fn prepare_detach(
    world: &World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> Result<DetachPlan, StatusCode> {
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_some()
    {
        set_last_error("script detach cannot run during a managed callback dispatch");
        return Err(StatusCode::InternalError);
    }
    let entity = Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let Some(stored) = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
    else {
        set_last_error("script not found on entity");
        return Err(StatusCode::ScriptNotFound);
    };
    if stored.slot().gc_handle == 0 {
        set_last_error("script not found on entity");
        return Err(StatusCode::ScriptNotFound);
    }
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    Ok(DetachPlan {
        entity,
        script_type_id,
        entry: DispatchLifecycleEntry {
            gc_handle: stored.slot().gc_handle,
            entity_bits,
            script_type_id: script_type_id.0,
        },
        was_lifecycle_active: stored.is_lifecycle_active(),
        remove_native_fields,
    })
}

fn finish_detach(world: &mut World, plan: DetachPlan) -> StatusCode {
    let disable = plan.was_lifecycle_active.then(|| vec![plan.entry]);
    let teardown = catch_unwind(AssertUnwindSafe(|| {
        dispatch_lifecycle_teardown(world, disable.unwrap_or_default(), vec![plan.entry]);
    }));
    let cleanup = catch_unwind(AssertUnwindSafe(|| cleanup_detached_storage(world, &plan)));
    if let Err(payload) = teardown {
        crate::lifecycle_graph::abort_lifecycle_dispatch(world);
        resume_unwind(payload);
    }
    let cleanup_status = match cleanup {
        Ok(status) => status,
        Err(payload) => {
            crate::lifecycle_graph::abort_lifecycle_dispatch(world);
            resume_unwind(payload);
        }
    };
    if cleanup_status != StatusCode::Ok {
        crate::lifecycle_graph::abort_lifecycle_dispatch(world);
        return cleanup_status;
    }
    let flush = catch_unwind(AssertUnwindSafe(|| {
        crate::systems::sequential::flush_script_commands(world);
    }));
    if let Err(payload) = flush {
        crate::lifecycle_graph::abort_lifecycle_dispatch(world);
        resume_unwind(payload);
    }
    StatusCode::Ok
}

fn cleanup_detached_storage(world: &mut World, plan: &DetachPlan) -> StatusCode {
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    if plan.remove_native_fields {
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(plan.entity, plan.script_type_id);
    } else {
        world
            .resource_mut::<ManagedScriptStore>()
            .neutralize(plan.entity, plan.script_type_id);
    }
    crate::systems::remove_indexed_script(
        world,
        plan.entity,
        plan.script_type_id,
        revisions_before,
    );
    if let Err(error) = super::super::super::packet::script_owner_removed(
        world,
        plan.entry.entity_bits,
        plan.script_type_id.0,
    ) {
        let message = format!("script storage epoch exhausted during detach: {error}");
        set_last_error(&message);
        acacia_scripting_core::script_fatal::report(EngineAccessFatal {
            violation: EngineAccessViolation::Unknown,
            entity_bits: plan.entry.entity_bits,
            script_type_id: plan.script_type_id.0,
            message,
        });
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}
