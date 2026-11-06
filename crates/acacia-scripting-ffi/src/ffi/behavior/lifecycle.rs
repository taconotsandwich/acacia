use acacia_behavior::{BehaviorInstance, BehaviorInstanceId, BehaviorRuntimeSet, BehaviorVm};
use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::access::{invalid_handle, owner, validate_live_owner, with_bound_world_mut};
use super::input::graph_from_raw;

/// # Safety
///
/// When non-null, `graph_ptr` must point to `graph_len` readable bytes.
/// `out_handle` must point to a writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_create(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    graph_ptr: *const u8,
    graph_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("behavior handle output pointer is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { out_handle.write(0) };

    let graph = match unsafe { graph_from_raw(graph_ptr, graph_len) } {
        Ok(graph) => graph,
        Err(status) => return status,
    };
    let owner = owner(entity, script_type_id, attachment_identity);
    let instance = BehaviorInstance::new(owner, BehaviorVm::new(graph));
    let result = with_bound_world_mut(|world| {
        validate_live_owner(world, owner)?;
        if let Some(set) = world.get_component_mut::<BehaviorRuntimeSet>(owner.entity) {
            return Ok(set.insert(instance));
        }
        if world
            .component_registry()
            .get(ComponentTypeId::of::<BehaviorRuntimeSet>())
            .is_none()
        {
            set_last_error("native behavior runtime component is not registered");
            return Err(StatusCode::InternalError);
        }
        let mut set = BehaviorRuntimeSet::default();
        let handle = set.insert(instance);
        world.add_component(owner.entity, set);
        Ok(handle)
    });
    match result {
        Ok(handle) => {
            unsafe { out_handle.write(handle.to_bits()) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_destroy(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
) -> StatusCode {
    let owner = owner(entity, script_type_id, attachment_identity);
    match with_bound_world_mut(|world| {
        validate_live_owner(world, owner)?;
        let id = BehaviorInstanceId::from_bits(handle);
        let remove_component = {
            let Some(set) = world.get_component_mut::<BehaviorRuntimeSet>(owner.entity) else {
                return Err(invalid_handle("behavior instance handle is stale"));
            };
            let Some(instance) = set.get(id) else {
                return Err(invalid_handle("behavior instance handle is stale"));
            };
            if instance.owner() != owner {
                return Err(invalid_handle("behavior instance owner does not match"));
            }
            if set.remove(id).is_none() {
                return Err(invalid_handle("behavior instance handle is stale"));
            }
            set.is_empty()
        };
        if remove_component {
            world.remove_component::<BehaviorRuntimeSet>(owner.entity);
        }
        Ok(())
    }) {
        Ok(()) => StatusCode::Ok,
        Err(status) => status,
    }
}
