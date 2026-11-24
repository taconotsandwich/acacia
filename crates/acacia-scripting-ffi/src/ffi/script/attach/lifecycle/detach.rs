use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_active_world;
use acacia_scripting_core::managed_dispatch::{
    ActiveManagedDispatchSerial, DispatchControlBatch, dispatch_controls_then,
};
use acacia_scripting_core::script_commands::{self, CommandStatusScope};
use acacia_scripting_core::script_fatal::{EngineAccessFatal, EngineAccessViolation};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};
use acacia_scripting_core::script_teardown::{
    is_script_attachment_retiring, with_script_attachment_retiring,
};
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, ManagedScriptStore, StatusCode};

use crate::lifecycle_graph::dispatch_lifecycle_teardown;

#[cfg(test)]
#[path = "../../../../tests/ffi/script/attach/lifecycle/detach/mod.rs"]
mod tests;

struct DetachPlan {
    entity: Entity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
    entry: DispatchLifecycleEntry,
    was_lifecycle_active: bool,
    remove_native_fields: bool,
}

#[derive(Clone, Copy)]
enum DetachAccess {
    Bound,
    Administrative,
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_detach(entity: FfiEntity, type_id: FfiScriptTypeId) -> StatusCode {
    CommandStatusScope::capture(|| {
        tracing::trace!(
            "acacia_script_detach called entity={:?} type_id={:?}",
            entity,
            type_id
        );
        detach_from_bound_world(entity, type_id, true)
    })
}

pub fn acacia_script_detach_for_reload_from_world(
    world: &mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    detach_from_world(world, entity, type_id, false)
}

pub fn acacia_script_detach_from_world(
    world: &mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    detach_from_world(world, entity, type_id, true)
}

fn detach_from_bound_world(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> StatusCode {
    with_active_world(|world| {
        match prepare_detach(
            world,
            entity,
            type_id,
            remove_native_fields,
            DetachAccess::Bound,
        ) {
            Ok(plan) => finish_detach(world, plan),
            Err(status) => status,
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn detach_from_world(
    world: &mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> StatusCode {
    let plan = match prepare_detach(
        world,
        entity,
        type_id,
        remove_native_fields,
        DetachAccess::Administrative,
    ) {
        Ok(plan) => plan,
        Err(status) => return status,
    };
    finish_detach(world, plan)
}

fn prepare_detach(
    world: &mut World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
    access: DetachAccess,
) -> Result<DetachPlan, StatusCode> {
    let entity = Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if crate::systems::is_entity_retiring(world, entity) {
        set_last_error("entity is retiring");
        return Err(StatusCode::EntityDead);
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let (gc_handle, was_lifecycle_active, attachment_identity) = {
        let store = world.get_resource::<ManagedScriptStore>();
        let Some(stored) = store
            .as_deref()
            .and_then(|store| store.get(entity, script_type_id))
        else {
            set_last_error("script not found on entity");
            return Err(StatusCode::ScriptNotFound);
        };
        if stored.slot().gc_handle == 0 {
            set_last_error("script not found on entity");
            return Err(StatusCode::ScriptNotFound);
        }
        (
            stored.slot().gc_handle,
            stored.is_lifecycle_active(),
            stored.attachment_identity(),
        )
    };
    if (matches!(access, DetachAccess::Bound)
        && crate::systems::is_script_retiring(world, entity, script_type_id))
        || is_script_attachment_retiring(world, entity, script_type_id, attachment_identity)
    {
        set_last_error("script attachment is retiring");
        return Err(StatusCode::ScriptNotFound);
    }
    if !acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        || acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world)
    {
        set_last_error("managed script lifecycle dispatcher is unavailable");
        return Err(StatusCode::InternalError);
    }
    if !crate::systems::begin_script_retirement(world, entity, script_type_id) {
        set_last_error("script is already retiring");
        return Err(StatusCode::ScriptNotFound);
    }
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    Ok(DetachPlan {
        entity,
        script_type_id,
        attachment_identity,
        entry: DispatchLifecycleEntry {
            gc_handle,
            entity_bits,
            script_type_id: script_type_id.0,
        },
        was_lifecycle_active,
        remove_native_fields,
    })
}

fn finish_detach(world: &mut World, plan: DetachPlan) -> StatusCode {
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_some()
    {
        return defer_detach(world, plan);
    }

    let retirement = (plan.entity, plan.script_type_id);
    let attachment_identity = plan.attachment_identity;
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_script_attachment_retiring(
            world,
            retirement.0,
            retirement.1,
            attachment_identity,
            |world| finish_immediate_detach(world, &plan),
        )
    }));
    crate::systems::finish_script_retirement(world, retirement.0, retirement.1);
    match result {
        Ok(status) => status,
        Err(payload) => resume_unwind(payload),
    }
}

fn defer_detach(world: &mut World, plan: DetachPlan) -> StatusCode {
    let retirement = (plan.entity, plan.script_type_id);
    let attachment_identity = plan.attachment_identity;
    let controls = detach_controls(&plan);
    let accepted = with_script_attachment_retiring(
        world,
        retirement.0,
        retirement.1,
        attachment_identity,
        |world| {
            dispatch_controls_then(world, controls, move |world| {
                let result =
                    catch_unwind(AssertUnwindSafe(|| cleanup_detached_storage(world, &plan)));
                crate::systems::finish_script_retirement(world, plan.entity, plan.script_type_id);
                match result {
                    Ok(StatusCode::Ok) => {}
                    Ok(_) => crate::lifecycle_graph::abort_lifecycle_dispatch(world),
                    Err(payload) => {
                        crate::lifecycle_graph::abort_lifecycle_dispatch(world);
                        resume_unwind(payload);
                    }
                }
            })
        },
    );
    if accepted {
        StatusCode::Ok
    } else {
        crate::systems::finish_script_retirement(world, retirement.0, retirement.1);
        set_last_error("managed script detach lifecycle dispatch was rejected");
        StatusCode::InternalError
    }
}

fn finish_immediate_detach(world: &mut World, plan: &DetachPlan) -> StatusCode {
    let disable = plan.was_lifecycle_active.then(|| vec![plan.entry]);
    let teardown = catch_unwind(AssertUnwindSafe(|| {
        dispatch_lifecycle_teardown(world, disable.unwrap_or_default(), vec![plan.entry])
    }));
    if matches!(&teardown, Ok(false)) {
        set_last_error("managed script detach lifecycle dispatch was rejected");
        return StatusCode::InternalError;
    }
    let cleanup = catch_unwind(AssertUnwindSafe(|| cleanup_detached_storage(world, plan)));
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
    // An outer deferred scope owns the flush. Draining here would advance the
    // core-command generation underneath that scope's checkpoint, so its commit
    // would fail the drained-while-live assertion. Same ambient-deferred rule the
    // despawn teardown observers follow.
    if !script_commands::is_deferred_for(world) {
        let flush = catch_unwind(AssertUnwindSafe(|| {
            crate::systems::sequential::flush_script_commands(world);
        }));
        if let Err(payload) = flush {
            crate::lifecycle_graph::abort_lifecycle_dispatch(world);
            resume_unwind(payload);
        }
    }
    StatusCode::Ok
}

fn detach_controls(plan: &DetachPlan) -> Vec<DispatchControlBatch> {
    let mut controls = Vec::with_capacity(2);
    if plan.was_lifecycle_active {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Disable,
            entries: vec![plan.entry],
        });
    }
    controls.push(DispatchControlBatch::Lifecycle {
        control: ScriptDispatchControl::Destroy,
        entries: vec![plan.entry],
    });
    controls
}

fn cleanup_detached_storage(world: &mut World, plan: &DetachPlan) -> StatusCode {
    register_package_hooks();
    for hook in crate::package_hooks::detach_hooks() {
        hook(
            world,
            plan.entity,
            plan.script_type_id,
            plan.attachment_identity,
        );
    }
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    if plan.remove_native_fields {
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(plan.entity, plan.script_type_id);
        acacia_scripting_core::managed_component::remove(world, plan.entity, plan.script_type_id);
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
        plan.attachment_identity,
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

fn register_package_hooks() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-behavior")]
        {
            struct BehaviorDetach;
            crate::package_hooks::register_detach_hook::<BehaviorDetach>(
                |world, entity, script_type_id, attachment_identity| {
                    crate::ffi::behavior::remove_owner_instances(
                        world,
                        acacia_behavior::BehaviorOwner::new(
                            entity,
                            script_type_id.0,
                            attachment_identity,
                        ),
                    );
                },
            );
        }
    });
}
