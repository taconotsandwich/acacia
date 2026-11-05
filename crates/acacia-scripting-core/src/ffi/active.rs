use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::{FfiBool, FfiEntity};

fn get_active_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiBool {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return FfiBool::FALSE;
    }
    if is_deferred() {
        if let Some(active) = crate::script_commands::overlay_get_active(e) {
            return FfiBool::from(active);
        }
    }
    let disabled = world.get::<acacia_ecs::disable::Disabled>(e).is_some();
    FfiBool::from(!disabled)
}

fn get_active_in_hierarchy_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiBool {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return FfiBool::FALSE;
    }
    FfiBool::from(world.is_active_in_hierarchy(e))
}

/// Return whether the entity's own active state is true (i.e. it does NOT have
/// the `Disabled` marker component). Returns `FfiBool::FALSE` if the entity is
/// dead or no World is set. A state set earlier in the same script callback,
/// also on a node root spawned in it, reads back before the flush applies it.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_active(entity: FfiEntity) -> FfiBool {
    with_world(|world| get_active_from_world(world, entity)).unwrap_or(FfiBool::FALSE)
}

/// Batch variant of [`acacia_entity_get_active`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiBool` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_active_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    match with_world(|world| {
        for (&entity, out_value) in entities.iter().zip(out_values.iter_mut()) {
            *out_value = get_active_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the entity's active state. Uses `World::set_active` which propagates
/// inherited activity to descendants.
///
/// On a node root spawned earlier in the same script callback, the state
/// applies when the spawn does at the flush.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_active(entity: FfiEntity, active: FfiBool) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    let active = bool::from(active);
    if is_deferred() {
        match with_world(|world| {
            if !world.is_alive(e) {
                return StatusCode::EntityDead;
            }
            let current = crate::script_commands::overlay_get_active(e)
                .unwrap_or_else(|| world.get::<acacia_ecs::disable::Disabled>(e).is_none());
            // A root spawned earlier in this callback has no components until
            // the flush, so its authored state is unknown and the write queues.
            if current == active && !crate::script_commands::is_pending_node_root(world, e) {
                return StatusCode::Ok;
            }
            crate::script_commands::overlay_record_active(e, active);
            access::enqueue(CoreCommand::SetActive { entity: e, active });
            StatusCode::Ok
        }) {
            Some(StatusCode::Ok) => return StatusCode::Ok,
            Some(StatusCode::EntityDead) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Some(status) => return status,
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::set_active(e, active) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Batch variant of [`acacia_entity_set_active`].
///
/// Each item follows scalar active-set semantics. When `statuses` is non-null,
/// it receives one status per item. The return value is `Ok` only when every
/// item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `active_values` must point to `count` readable
/// `FfiBool` values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_active_batch(
    entities: *const FfiEntity,
    active_values: *const FfiBool,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if active_values.is_null() {
        set_last_error("null active-values pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let active_values = unsafe { std::slice::from_raw_parts(active_values, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, &active)) in entities.iter().zip(active_values.iter()).enumerate() {
        let status = acacia_entity_set_active(entity, active);
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Return whether the entity is active in the full hierarchy: neither it nor
/// any ancestor is `Disabled`.
///
/// Returns `FfiBool::FALSE` if the entity is dead or no World is set.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_active_in_hierarchy(entity: FfiEntity) -> FfiBool {
    with_world(|world| get_active_in_hierarchy_from_world(world, entity)).unwrap_or(FfiBool::FALSE)
}

/// Batch variant of [`acacia_entity_get_active_in_hierarchy`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiBool` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_active_in_hierarchy_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiBool,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    match with_world(|world| {
        for (&entity, out_value) in entities.iter().zip(out_values.iter_mut()) {
            *out_value = get_active_in_hierarchy_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/active/mod.rs"]
mod tests;
