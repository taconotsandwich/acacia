use crate::error_buffer::{report, set_last_error};
use crate::ffi::batch::{each_status, fill_in_world};
use crate::ffi::{access, world_ptr::with_world};
use crate::script_commands::{CoreCommand, is_deferred};
use crate::status::StatusCode;
use crate::types::FfiEntity;
use acacia_ffi_abi::{out_slice, query_out_slice, slice};

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    access::ffi_entity(e)
}

fn get_parent_from_world(world: &acacia_ecs::World, entity: FfiEntity) -> FfiEntity {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        return FfiEntity(0);
    }
    if is_deferred()
        && let Some(parent) = crate::script_commands::overlay_get_parent(e)
    {
        return parent.map_or(FfiEntity(0), entity_to_ffi);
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_parent(entity: FfiEntity) -> FfiEntity {
    acacia_ffi_abi::guard(|| with_world(|world| get_parent_from_world(world, entity)).unwrap_or(FfiEntity(0)))
}

/// Batch variant of [`acacia_entity_get_parent`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_values` must point to `count` writable
/// `FfiEntity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_parent_batch(
    entities: *const FfiEntity,
    out_values: *mut FfiEntity,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `out_values` as `count` writable entities.
        let out_values = match unsafe { out_slice(out_values, count) } {
            Ok(out) => out,
            Err(err) => return report("out_values", err),
        };
        fill_in_world(entities.iter().copied(), out_values, get_parent_from_world)
    })
}

/// Set `parent` as the parent of `child`.
///
/// Returns `StatusCode::Ok` on success, `StatusCode::EntityDead` if either
/// entity is dead, or `StatusCode::InvalidArgument` for a self-parent or cycle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_parent(child: FfiEntity, parent: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| set_parent(child, parent))
}

fn set_parent(child: FfiEntity, parent: FfiEntity) -> StatusCode {
    let c = acacia_core::Entity::from(child);
    let p = acacia_core::Entity::from(parent);
    let status = if is_deferred() {
        let status = access::validate_parent_assignment(c, p, true);
        if status == StatusCode::Ok {
            crate::script_commands::overlay_record_parent(c, Some(p));
            access::enqueue(CoreCommand::SetParent { child: c, parent: p });
        }
        status
    } else {
        access::set_parent(c, p)
    };
    match status {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InvalidArgument => {
            if c == p {
                set_last_error("entity cannot be its own parent");
            } else {
                set_last_error("parent assignment would create a hierarchy cycle");
            }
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_parent_batch(
    children: *const FfiEntity,
    parents: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `children` as `count` readable entities.
        let children = match unsafe { slice(children, count) } {
            Ok(children) => children,
            Err(err) => return report("children", err),
        };
        // SAFETY: C# passes `parents` as `count` readable entities.
        let parents = match unsafe { slice(parents, count) } {
            Ok(parents) => parents,
            Err(err) => return report("parents", err),
        };
        // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
        let statuses = match unsafe { query_out_slice(statuses, count) } {
            Ok(statuses) => statuses,
            Err(err) => return report("statuses", err),
        };
        let items = children.iter().copied().zip(parents.iter().copied());
        each_status(items, statuses, |(child, parent)| set_parent(child, parent))
    })
}

/// Remove the parent of `child`, making it a root entity.
///
/// No-op (returns `Ok`) if the entity has no parent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_remove_parent(child: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| remove_parent(child))
}

fn remove_parent(child: FfiEntity) -> StatusCode {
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_remove_parent_batch(
    children: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `children` as `count` readable entities.
        let children = match unsafe { slice(children, count) } {
            Ok(children) => children,
            Err(err) => return report("children", err),
        };
        // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
        let statuses = match unsafe { query_out_slice(statuses, count) } {
            Ok(statuses) => statuses,
            Err(err) => return report("statuses", err),
        };
        each_status(children.iter().copied(), statuses, remove_parent)
    })
}

/// Return the number of children of `entity`, or 0 if it has none, is dead,
/// or no World is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_child_count(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| with_world(|world| get_child_count_from_world(world, entity)).unwrap_or(0))
}

/// Batch variant of [`acacia_entity_get_child_count`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out_counts` must point to `count` writable `i32`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_child_count_batch(
    entities: *const FfiEntity,
    out_counts: *mut i32,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `out_counts` as `count` writable counts.
        let out_counts = match unsafe { out_slice(out_counts, count) } {
            Ok(out) => out,
            Err(err) => return report("out_counts", err),
        };
        fill_in_world(entities.iter().copied(), out_counts, get_child_count_from_world)
    })
}

/// Return the child at `index` under `entity`, or `FfiEntity(0)` if the index
/// is out of range, the entity has no children, is dead, or no World is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_child(entity: FfiEntity, index: i32) -> FfiEntity {
    acacia_ffi_abi::guard(|| with_world(|world| get_child_from_world(world, entity, index)).unwrap_or(FfiEntity(0)))
}

/// Batch variant of [`acacia_entity_get_child`].
///
/// # Safety
///
/// If `count` is greater than zero, `entities` and `indices` must each point to
/// `count` readable values and `out_values` must point to `count` writable
/// `FfiEntity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_child_batch(
    entities: *const FfiEntity,
    indices: *const i32,
    out_values: *mut FfiEntity,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `indices` as `count` readable indices.
        let indices = match unsafe { slice(indices, count) } {
            Ok(indices) => indices,
            Err(err) => return report("indices", err),
        };
        // SAFETY: C# passes `out_values` as `count` writable entities.
        let out_values = match unsafe { out_slice(out_values, count) } {
            Ok(out) => out,
            Err(err) => return report("out_values", err),
        };
        let items = entities.iter().copied().zip(indices.iter().copied());
        fill_in_world(items, out_values, |world, (entity, index)| {
            get_child_from_world(world, entity, index)
        })
    })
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_children_batch(
    entities: *const FfiEntity,
    out_children: *mut FfiEntity,
    out_counts: *mut i32,
    children_per_entity: i32,
    count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if count == 0 {
            return StatusCode::Ok;
        }
        // SAFETY: C# passes `entities` as `count` readable entities.
        let entities = match unsafe { slice(entities, count) } {
            Ok(entities) => entities,
            Err(err) => return report("entities", err),
        };
        // SAFETY: C# passes `out_counts` as `count` writable counts.
        let out_counts = match unsafe { out_slice(out_counts, count) } {
            Ok(out) => out,
            Err(err) => return report("out_counts", err),
        };
        let children_per_entity = match validate_batch_capacity(children_per_entity, "children per entity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let output_len = match batch_output_len(count, children_per_entity) {
            Ok(value) => value,
            Err(status) => return status,
        };
        // SAFETY: C# passes `out_children` as `count * children_per_entity`
        // writable entities.
        let out_children = match unsafe { out_slice(out_children, output_len) } {
            Ok(out) => out,
            Err(err) => return report("out_children", err),
        };
        for out_count in out_counts.iter_mut() {
            out_count.write(0);
        }

        match with_world(|world| {
            let slots = out_children.chunks_mut(children_per_entity);
            for ((&entity, out_count), out_slot) in entities.iter().zip(out_counts).zip(slots) {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    continue;
                }
                let Some(children) = world.get_component::<acacia_ecs::hierarchy::Children>(e) else {
                    continue;
                };
                let mut written = 0;
                for (child, out_child) in children.0.iter().zip(out_slot) {
                    out_child.write(entity_to_ffi(*child));
                    written += 1;
                }
                out_count.write(written);
            }
        }) {
            Some(()) => StatusCode::Ok,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/ffi/hierarchy/mod.rs"]
mod tests;
