use acacia_behavior::{BehaviorInstance, BehaviorInstanceId, BehaviorRuntimeSet, BehaviorVm, ExitCause};
use acacia_core::ComponentTypeId;
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{invalid_handle, owner, runtime_set, validate_live_owner, with_bound_world_mut};
use super::input::parse_graph;
use super::tasks::{bind_tasks, task_world};

/// # Safety
///
/// `graph_ptr` points to `graph_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_create(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    graph_ptr: *const u8,
    graph_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let mut out_handle = out_handle;
        out_handle.reborrow().write(0);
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
        let result = with_bound_world_mut(|world| {
            validate_live_owner(world, owner)?;
            let tasks = bind_tasks(world, &graph)?;
            let instance = BehaviorInstance::new(owner, BehaviorVm::new(graph)).with_tasks(tasks);
            if let Some(mut set) = world.get_component_mut::<BehaviorRuntimeSet>(owner.entity) {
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
                out_handle.write(handle.value());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_destroy(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = owner(entity, script_type_id, attachment_identity);
        match with_bound_world_mut(|world| {
            validate_live_owner(world, owner)?;
            let id = BehaviorInstanceId::from_bits(handle);
            let remove_component = {
                let mut row = runtime_set(world, owner.entity);
                let Some(set) = row.as_mut().and_then(|row| row.typed_mut::<BehaviorRuntimeSet>()) else {
                    return Err(invalid_handle("behavior instance handle is stale"));
                };
                let Some(instance) = set.get(id) else {
                    return Err(invalid_handle("behavior instance handle is stale"));
                };
                if instance.owner() != owner {
                    return Err(invalid_handle("behavior instance owner does not match"));
                }
                let Some(mut instance) = set.remove(id) else {
                    return Err(invalid_handle("behavior instance handle is stale"));
                };
                instance.end_tasks(&task_world(world), ExitCause::Cancelled);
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
    })
}
