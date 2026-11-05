use acacia_behavior::{BehaviorVm, LayerStatus, LeafResult, VmError, VmYield};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBehaviorYield, FfiEntity, StatusCode};

use super::access::{owner, with_instance_mut};
use super::input::{graph_from_raw, map_vm_error, utf8_from_raw};
use super::wire::encode_yield;

unsafe fn advance(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: *mut FfiBehaviorYield,
    operation: impl FnOnce(&mut BehaviorVm) -> Result<VmYield, VmError>,
) -> StatusCode {
    if out_yield.is_null() {
        set_last_error("behavior yield output pointer is null");
        return StatusCode::InvalidArgument;
    }
    let owner = owner(entity, script_type_id, attachment_identity);
    let result = with_instance_mut(owner, handle, |vm| {
        let yielded = operation(vm).map_err(map_vm_error)?;
        encode_yield(vm, yielded)
    });
    match result {
        Ok(yielded) => {
            unsafe { out_yield.write(yielded) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_tick(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    delta_time: f32,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.begin_tick(delta_time),
        )
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_resume_condition(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    value: u8,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.submit(LeafResult::Condition(value != 0)),
        )
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_resume_task(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    status: u8,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    let status = match status {
        0 => LayerStatus::Running,
        1 => LayerStatus::Success,
        2 => LayerStatus::Failure,
        _ => {
            set_last_error("behavior task status must be in the range 0..=2");
            return StatusCode::InvalidArgument;
        }
    };
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.submit(LeafResult::Task(status)),
        )
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_resume_action(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.submit(LeafResult::Action),
        )
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_continue_event(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            BehaviorVm::continue_event,
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_cancel(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
) -> StatusCode {
    let owner = owner(entity, script_type_id, attachment_identity);
    match with_instance_mut(owner, handle, |vm| {
        vm.cancel_operation().map_err(map_vm_error)
    }) {
        Ok(()) => StatusCode::Ok,
        Err(status) => status,
    }
}

/// # Safety
///
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_reset(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            BehaviorVm::begin_reset,
        )
    }
}

/// # Safety
///
/// When non-null, `region_ptr` and `state_ptr` must point to `region_len` and
/// `state_len` readable UTF-8 bytes respectively. `out_yield` must point to a
/// writable `FfiBehaviorYield`.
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
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    let region = match unsafe { utf8_from_raw(region_ptr, region_len, "behavior region name") } {
        Ok(region) => region,
        Err(status) => return status,
    };
    let state = match unsafe { utf8_from_raw(state_ptr, state_len, "behavior state name") } {
        Ok(state) => state,
        Err(status) => return status,
    };
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.begin_force_state(region, state),
        )
    }
}

/// # Safety
///
/// When non-null, `graph_ptr` must point to `graph_len` readable bytes.
/// `out_yield` must point to a writable `FfiBehaviorYield`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_swap(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    graph_ptr: *const u8,
    graph_len: i32,
    preserve_state: u8,
    out_yield: *mut FfiBehaviorYield,
) -> StatusCode {
    let graph = match unsafe { graph_from_raw(graph_ptr, graph_len) } {
        Ok(graph) => graph,
        Err(status) => return status,
    };
    unsafe {
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |vm| vm.begin_swap(graph, preserve_state != 0),
        )
    }
}
