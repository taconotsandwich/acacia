use crate::ffi_types::FfiBehaviorYield;
use acacia_core::engine::EntityBits;
use std::num::NonZeroU32;

use acacia_behavior::{BehaviorInstance, ExitCause, LayerStatus, LeafResult, VmError, VmYield};
use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out, slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{owner, validate_live_owner, with_bound_world, with_instance_mut};
use super::input::{map_vm_error, parse_graph};
use super::tasks::{bind_tasks, task_world};
use super::wire::encode_yield;

pub(super) fn advance(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: Out<'_, FfiBehaviorYield>,
    operation: impl FnOnce(&mut BehaviorInstance) -> Result<VmYield, VmError>,
) -> StatusCode {
    if out_yield.is_null() {
        return report("out_yield", ArgError::Null { len: None });
    }
    let owner = owner(entity, script_type_id, attachment_identity);
    let result = with_instance_mut(owner, handle, |instance, world| {
        let first = operation(instance);
        let yielded = instance.drive(&task_world(world), first).map_err(map_vm_error)?;
        encode_yield(instance.vm(), yielded)
    });
    match result {
        Ok(yielded) => {
            out_yield.write(yielded);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_tick(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    delta_time: f32,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().begin_tick(delta_time),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_resume_condition(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    value: u8,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().submit(LeafResult::Condition(value != 0)),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_resume_task(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    status: u8,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let status = match status {
            0 => LayerStatus::Running,
            1 => LayerStatus::Success,
            2 => LayerStatus::Failure,
            _ => {
                set_last_error("behavior task status must be in the range 0..=2");
                return StatusCode::InvalidArgument;
            }
        };
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().submit(LeafResult::Task(status)),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_resume_action(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().submit(LeafResult::Action),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_continue_event(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().continue_event(),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_cancel(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = owner(entity, script_type_id, attachment_identity);
        match with_instance_mut(owner, handle, |instance, _| {
            instance.vm_mut().cancel_operation().map_err(map_vm_error)
        }) {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_reset(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().begin_reset(),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_stop(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    cause: u8,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cause = match cause {
            value if value == ExitCause::Cancelled as u8 => ExitCause::Cancelled,
            value if value == ExitCause::Disabled as u8 => ExitCause::Disabled,
            _ => {
                set_last_error("behavior stop cause must be Cancelled or Disabled");
                return StatusCode::InvalidArgument;
            }
        };
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().begin_stop(cause),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_set_paused(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    paused: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = owner(entity, script_type_id, attachment_identity);
        match with_instance_mut(owner, handle, |instance, _| {
            let vm = instance.vm_mut();
            if paused != 0 { vm.pause() } else { vm.resume() }.map_err(map_vm_error)
        }) {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

/// Binds the task target identifier `target` to `bound`, for the native
/// tasks configured to act on it. An entity of generation 0, which none
/// ever has, unbinds the target. The owner's identifier, 0, is refused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_bind_target(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    target: u32,
    bound: FfiEntity,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(target) = NonZeroU32::new(target) else {
            set_last_error("behavior task target 0 always means the owner");
            return StatusCode::InvalidArgument;
        };
        let bound = Entity::from(bound);
        let owner = owner(entity, script_type_id, attachment_identity);
        match with_instance_mut(owner, handle, |instance, _| {
            if bound.generation() == 0 {
                instance.unbind_target(target);
            } else {
                instance.bind_target(target, bound);
            }
            Ok(())
        }) {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

/// # Safety
///
/// `region_ptr` and `state_ptr` point to `region_len` and `state_len` readable
/// bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_force_state(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    region_ptr: *const u8,
    region_len: i32,
    state_ptr: *const u8,
    state_len: i32,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `region_ptr` as `region_len` readable UTF-8 bytes.
        let region = match unsafe { utf8(region_ptr, region_len) } {
            Ok(region) => region,
            Err(err) => return report("region_ptr", err),
        };
        // SAFETY: C# passes `state_ptr` as `state_len` readable UTF-8 bytes.
        let state = match unsafe { utf8(state_ptr, state_len) } {
            Ok(state) => state,
            Err(err) => return report("state_ptr", err),
        };
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().begin_force_state(region, state),
        )
    })
}

/// # Safety
///
/// `graph_ptr` points to `graph_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_swap(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    graph_ptr: *const u8,
    graph_len: i32,
    preserve_state: u8,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `graph_ptr` as `graph_len` readable bytes.
        let graph = match unsafe { slice(graph_ptr, graph_len) } {
            Ok(graph) => graph,
            Err(err) => return report("graph_ptr", err),
        };
        let graph = match parse_graph(graph) {
            Ok(graph) => graph,
            Err(status) => return status,
        };
        let owner = owner(entity, script_type_id, attachment_identity);
        let tasks = match with_bound_world(|world| {
            validate_live_owner(world, owner)?;
            bind_tasks(world, &graph)
        }) {
            Ok(tasks) => tasks,
            Err(status) => return status,
        };
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.begin_swap(graph, preserve_state != 0, tasks),
        )
    })
}
