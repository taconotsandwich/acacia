use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{is_deferred, CoreCommand};
use crate::status::StatusCode;
use crate::types::FfiEntity;

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    access::ffi_entity(e)
}

fn get_parent_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiEntity {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return FfiEntity(0);
    }
    if is_deferred() {
        if let Some(parent) = crate::script_commands::overlay_get_parent(e) {
            return parent.map_or(FfiEntity(0), entity_to_ffi);
        }
    }
    match world.get_component::<acacia_ecs::hierarchy::Parent>(e) {
        Some(p) => entity_to_ffi(p.0),
        None => FfiEntity(0),
    }
}

fn get_child_count_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> i32 {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return 0;
    }
    match world.get_component::<acacia_ecs::hierarchy::Children>(e) {
        Some(c) => c.0.len() as i32,
        None => 0,
    }
}

fn get_child_from_world(world: &acacia_ecs::World, entity: FfiEntity, index: i32) -> FfiEntity {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) || index < 0 {
        return FfiEntity(0);
    }
    match world.get_component::<acacia_ecs::hierarchy::Children>(e) {
        Some(c) => {
            let idx = index as usize;
            if idx < c.0.len() {
                entity_to_ffi(c.0[idx])
            } else {
                FfiEntity(0)
            }
        }
        None => FfiEntity(0),
    }
}

fn validate_batch_capacity(capacity: i32, name: &str) -> Result<usize, StatusCode> {
    if capacity <= 0 {
        set_last_error(&format!("{name} must be greater than zero"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(capacity as usize)
}

fn batch_output_len(count: usize, per_item_capacity: usize) -> Result<usize, StatusCode> {
    count.checked_mul(per_item_capacity).ok_or_else(|| {
        set_last_error("batch output length overflow");
        StatusCode::InvalidArgument
    })
}

/// Return the parent of `entity`, or `FfiEntity(0)` if it has no parent,
/// is dead, or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_parent(entity: FfiEntity) -> FfiEntity {
    with_world(|world| get_parent_from_world(world, entity)).unwrap_or(FfiEntity(0))
}

/// Batch variant of [`acacia_entity_get_parent`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiEntity` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_parent_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiEntity,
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
            *out_value = get_parent_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set `parent` as the parent of `child`.
///
/// Returns `StatusCode::Ok` on success, `StatusCode::EntityDead` if either
/// entity is dead, or `StatusCode::InvalidArgument` if child == parent.
#[no_mangle]
pub extern "C" fn acacia_entity_set_parent(child: FfiEntity, parent: FfiEntity) -> StatusCode {
    let c = acacia_core::Entity::from(child);
    let p = acacia_core::Entity::from(parent);
    if is_deferred() {
        match (access::is_alive(c), access::is_alive(p)) {
            (Ok(true), Ok(true)) if c != p => {
                // The dimension marker is authoritative: reject an edge that
                // would violate the strict v1 hierarchy rules before recording
                // the overlay or enqueueing the reparent.
                if access::set_parent_edge_allowed(c, p) == Some(false) {
                    set_last_error(
                        "cannot reparent a node under a parent of a different dimension",
                    );
                    return StatusCode::DimensionMismatch;
                }
                crate::script_commands::overlay_record_parent(c, Some(p));
                access::enqueue(CoreCommand::SetParent {
                    child: c,
                    parent: p,
                });
                return StatusCode::Ok;
            }
            (Ok(true), Ok(true)) => {
                set_last_error("entity cannot be its own parent");
                return StatusCode::InvalidArgument;
            }
            (Ok(false), _) | (_, Ok(false)) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            _ => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::set_parent(c, p) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InvalidArgument => {
            set_last_error("entity cannot be its own parent");
            StatusCode::InvalidArgument
        }
        StatusCode::DimensionMismatch => {
            set_last_error("cannot reparent a node under a parent of a different dimension");
            StatusCode::DimensionMismatch
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Batch variant of [`acacia_entity_set_parent`].
///
/// Each item follows scalar parent-set semantics. When `statuses` is non-null,
/// it receives one status per item. The return value is `Ok` only when every
/// item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `children` and `parents` must each point to
/// `count` readable `FfiEntity` values. `statuses`, when non-null, must point
/// to `count` writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_parent_batch(
    children: *const FfiEntity,
    parents: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if children.is_null() {
        set_last_error("null children pointer");
        return StatusCode::InvalidArgument;
    }
    if parents.is_null() {
        set_last_error("null parents pointer");
        return StatusCode::InvalidArgument;
    }

    let children = unsafe { std::slice::from_raw_parts(children, count) };
    let parents = unsafe { std::slice::from_raw_parts(parents, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&child, &parent)) in children.iter().zip(parents.iter()).enumerate() {
        let status = acacia_entity_set_parent(child, parent);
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

/// Remove the parent of `child`, making it a root entity.
///
/// No-op (returns `Ok`) if the entity has no parent.
#[no_mangle]
pub extern "C" fn acacia_entity_remove_parent(child: FfiEntity) -> StatusCode {
    let c = acacia_core::Entity::from(child);
    if is_deferred() {
        match access::is_alive(c) {
            Ok(true) => {
                crate::script_commands::overlay_record_parent(c, None);
                access::enqueue(CoreCommand::RemoveParent(c));
                return StatusCode::Ok;
            }
            Ok(false) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Err(_) => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        }
    }
    match access::remove_parent(c) {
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

/// Batch variant of [`acacia_entity_remove_parent`].
///
/// Each item follows scalar parent-remove semantics. When `statuses` is
/// non-null, it receives one status per item. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `children` must point to `count` readable
/// `FfiEntity` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_remove_parent_batch(
    children: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if children.is_null() {
        set_last_error("null children pointer");
        return StatusCode::InvalidArgument;
    }

    let children = unsafe { std::slice::from_raw_parts(children, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, &child) in children.iter().enumerate() {
        let status = acacia_entity_remove_parent(child);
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

/// Return the number of children of `entity`, or 0 if it has none, is dead,
/// or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_child_count(entity: FfiEntity) -> i32 {
    with_world(|world| get_child_count_from_world(world, entity)).unwrap_or(0)
}

/// Batch variant of [`acacia_entity_get_child_count`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_counts` must point to `count` writable `i32`
/// values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_child_count_batch(
    entities: *const FfiEntity,
    out_counts: *mut i32,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_counts.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_counts = unsafe { std::slice::from_raw_parts_mut(out_counts, count) };

    match with_world(|world| {
        for (&entity, out_count) in entities.iter().zip(out_counts.iter_mut()) {
            *out_count = get_child_count_from_world(world, entity);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return the child at `index` under `entity`, or `FfiEntity(0)` if the index
/// is out of range, the entity has no children, is dead, or no World is set.
#[no_mangle]
pub extern "C" fn acacia_entity_get_child(entity: FfiEntity, index: i32) -> FfiEntity {
    with_world(|world| get_child_from_world(world, entity, index)).unwrap_or(FfiEntity(0))
}

/// Batch variant of [`acacia_entity_get_child`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` and `indices` must each point to
/// `count` readable values and `out_values` must point to `count` writable
/// `FfiEntity` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_child_batch(
    entities: *const FfiEntity,
    indices: *const i32,
    out_values: *mut FfiEntity,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if indices.is_null() {
        set_last_error("null indices pointer");
        return StatusCode::InvalidArgument;
    }
    if out_values.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let indices = unsafe { std::slice::from_raw_parts(indices, count) };
    let out_values = unsafe { std::slice::from_raw_parts_mut(out_values, count) };

    match with_world(|world| {
        for ((&entity, &index), out_value) in entities
            .iter()
            .zip(indices.iter())
            .zip(out_values.iter_mut())
        {
            *out_value = get_child_from_world(world, entity, index);
        }
    }) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Batch variant that enumerates direct children into fixed-stride output slots.
///
/// `out_children` is interpreted as `count * children_per_entity` entries.
/// Children for parent `i` are written starting at `i * children_per_entity`,
/// and `out_counts[i]` receives the number written for that parent. Counts are
/// capped at `children_per_entity`.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` and `out_counts` must point to
/// arrays with at least `count` entries, and `out_children` must point to at
/// least `count * children_per_entity` entries.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_children_batch(
    entities: *const FfiEntity,
    out_children: *mut FfiEntity,
    out_counts: *mut i32,
    children_per_entity: i32,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out_children.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if out_counts.is_null() {
        set_last_error("null count pointer");
        return StatusCode::InvalidArgument;
    }

    let children_per_entity =
        match validate_batch_capacity(children_per_entity, "children per entity") {
            Ok(value) => value,
            Err(status) => return status,
        };
    let output_len = match batch_output_len(count, children_per_entity) {
        Ok(value) => value,
        Err(status) => return status,
    };

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out_children = unsafe { std::slice::from_raw_parts_mut(out_children, output_len) };
    let out_counts = unsafe { std::slice::from_raw_parts_mut(out_counts, count) };
    out_counts.fill(0);

    match with_world(|world| {
        for (index, &entity) in entities.iter().enumerate() {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                continue;
            }
            let Some(children) = world.get_component::<acacia_ecs::hierarchy::Children>(e) else {
                continue;
            };

            let start = index * children_per_entity;
            let end = start + children_per_entity;
            let out_slot = &mut out_children[start..end];
            let written = children.0.len().min(children_per_entity);
            for (child, out_child) in children.0.iter().zip(out_slot.iter_mut()).take(written) {
                *out_child = entity_to_ffi(*child);
            }
            out_counts[index] = written as i32;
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
#[path = "hierarchy/tests.rs"]
mod tests;
