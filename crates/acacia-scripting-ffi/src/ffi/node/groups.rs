use std::collections::HashMap;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

use super::{read_utf8, require_non_blank};
use acacia_ecs::IncludeInactive;

#[derive(Clone)]
pub(super) struct NodeGroups(pub(super) Vec<String>);

impl acacia_ecs::Component for NodeGroups {
    fn name() -> &'static str {
        "NodeGroups"
    }
}

fn validate_node_group_target(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> StatusCode {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    if !acacia_node::is_node_entity(world, entity) {
        set_last_error("entity is not a node");
        return StatusCode::InvalidArgument;
    }
    StatusCode::Ok
}

fn validate_group_batch_capacity(capacity: i32) -> Result<usize, StatusCode> {
    if capacity < 0 {
        set_last_error("nodes per group must be non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(capacity as usize)
}

fn group_batch_output_len(group_count: usize, nodes_per_group: usize) -> Result<usize, StatusCode> {
    match group_count.checked_mul(nodes_per_group) {
        Some(value) => Ok(value),
        None => {
            set_last_error("group batch output size overflow");
            Err(StatusCode::InvalidArgument)
        }
    }
}

unsafe fn read_group_batch_names(
    group_bytes: *const u8,
    group_bytes_len: i32,
    group_offsets: *const i32,
    group_lens: *const i32,
    group_count: usize,
) -> Result<Vec<String>, StatusCode> {
    if group_bytes.is_null() || group_offsets.is_null() || group_lens.is_null() {
        set_last_error("null group batch input pointer");
        return Err(StatusCode::InvalidArgument);
    }
    if group_bytes_len < 0 {
        set_last_error("invalid group byte buffer length");
        return Err(StatusCode::InvalidArgument);
    }

    let group_bytes = unsafe { std::slice::from_raw_parts(group_bytes, group_bytes_len as usize) };
    let group_offsets = unsafe { std::slice::from_raw_parts(group_offsets, group_count) };
    let group_lens = unsafe { std::slice::from_raw_parts(group_lens, group_count) };
    let mut groups = Vec::with_capacity(group_count);

    for index in 0..group_count {
        let offset = group_offsets[index];
        let len = group_lens[index];
        if offset < 0 || len < 0 {
            set_last_error(&format!("invalid group batch span at index {index}"));
            return Err(StatusCode::InvalidArgument);
        }

        let offset = offset as usize;
        let len = len as usize;
        let Some(end) = offset.checked_add(len) else {
            set_last_error(&format!("group batch span overflow at index {index}"));
            return Err(StatusCode::InvalidArgument);
        };
        if end > group_bytes.len() {
            set_last_error(&format!("group batch span out of range at index {index}"));
            return Err(StatusCode::InvalidArgument);
        }

        let group = std::str::from_utf8(&group_bytes[offset..end]).map_err(|_| {
            set_last_error(&format!("group at index {index} is not valid UTF-8"));
            StatusCode::InvalidArgument
        })?;
        if group.trim().is_empty() {
            set_last_error(&format!("group at index {index} cannot be empty"));
            return Err(StatusCode::InvalidArgument);
        }
        groups.push(group.to_string());
    }

    Ok(groups)
}

/// Add a live Node to a named group.
///
/// # Safety
///
/// `group_ptr` must point to valid UTF-8 bytes of length `group_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_group_add(
    entity: FfiEntity,
    group_ptr: *const u8,
    group_len: i32,
) -> StatusCode {
    let group = match read_utf8(group_ptr, group_len, "group") {
        Ok(group) => match require_non_blank(group, "group") {
            Ok(group) => group,
            Err(status) => return status,
        },
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        let status = validate_node_group_target(world, entity);
        if status != StatusCode::Ok {
            return status;
        }

        world.register_clonable_component::<NodeGroups>("NodeGroups");
        if let Some(groups) = world.get_component_mut::<NodeGroups>(entity) {
            if !groups.0.iter().any(|existing| existing == &group) {
                groups.0.push(group);
                groups.0.sort();
            }
        } else {
            world.add_component(entity, NodeGroups(vec![group]));
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Remove a live Node from a named group.
///
/// # Safety
///
/// `group_ptr` must point to valid UTF-8 bytes of length `group_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_group_remove(
    entity: FfiEntity,
    group_ptr: *const u8,
    group_len: i32,
) -> StatusCode {
    let group = match read_utf8(group_ptr, group_len, "group") {
        Ok(group) => match require_non_blank(group, "group") {
            Ok(group) => group,
            Err(status) => return status,
        },
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        let status = validate_node_group_target(world, entity);
        if status != StatusCode::Ok {
            return status;
        }

        if let Some(groups) = world.get_component_mut::<NodeGroups>(entity) {
            groups.0.retain(|existing| existing != &group);
            if groups.0.is_empty() {
                world.remove_component::<NodeGroups>(entity);
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return whether a live Node belongs to a named group.
///
/// # Safety
///
/// `group_ptr` must point to valid UTF-8 bytes of length `group_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_group_contains(
    entity: FfiEntity,
    group_ptr: *const u8,
    group_len: i32,
) -> FfiBool {
    let group = match read_utf8(group_ptr, group_len, "group") {
        Ok(group) => match require_non_blank(group, "group") {
            Ok(group) => group,
            Err(_) => return FfiBool::FALSE,
        },
        Err(_) => return FfiBool::FALSE,
    };

    with_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        FfiBool::from(
            acacia_node::is_node_entity(world, entity)
                && world
                    .get_component::<NodeGroups>(entity)
                    .is_some_and(|groups| groups.0.iter().any(|existing| existing == &group)),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

/// Find all live Nodes in a named group.
///
/// Returns the total number of matching Nodes. If `out_buf` is non-null, writes
/// up to `buf_len` entity handles into it.
///
/// # Safety
///
/// `group_ptr` must point to valid UTF-8 bytes of length `group_len`.
/// `out_buf` must point to at least `buf_len` writable entity slots, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_group(
    group_ptr: *const u8,
    group_len: i32,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if buf_len < 0 {
        set_last_error("invalid group output buffer length");
        return 0;
    }
    let group = match read_utf8(group_ptr, group_len, "group") {
        Ok(group) => match require_non_blank(group, "group") {
            Ok(group) => group,
            Err(_) => return 0,
        },
        Err(_) => return 0,
    };

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.entities(IncludeInactive) {
            if !acacia_node::is_node_entity(world, entity) {
                continue;
            }
            if !world
                .get_component::<NodeGroups>(entity)
                .is_some_and(|groups| groups.0.iter().any(|existing| existing == &group))
            {
                continue;
            }

            if !out_buf.is_null() && count < buf_len {
                *out_buf.add(count as usize) = FfiEntity::from(entity);
            }
            count += 1;
        }

        count
    })
    .unwrap_or_default()
}

/// Find live Nodes for several groups in one world scan.
///
/// `group_bytes` stores all group names in one concatenated byte buffer.
/// `group_offsets[i]` and `group_lens[i]` identify the UTF-8 bytes for query
/// `i`. `out_counts[i]` receives the total number of matching Nodes for that
/// group. If `nodes_per_group` is greater than zero, up to that many entity
/// handles are written for each group into fixed-stride slots starting at
/// `i * nodes_per_group`.
///
/// # Safety
///
/// If `group_count` is greater than zero, `group_bytes`, `group_offsets`,
/// `group_lens`, and `out_counts` must be valid readable/writable buffers for
/// their documented lengths. When `nodes_per_group` is greater than zero,
/// `out_buf` must point to at least `group_count * nodes_per_group` writable
/// entity slots.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_group_batch(
    group_bytes: *const u8,
    group_bytes_len: i32,
    group_offsets: *const i32,
    group_lens: *const i32,
    out_buf: *mut FfiEntity,
    out_counts: *mut i32,
    nodes_per_group: i32,
    group_count: usize,
) -> StatusCode {
    if group_count == 0 {
        return StatusCode::Ok;
    }
    if out_counts.is_null() {
        set_last_error("null group batch count pointer");
        return StatusCode::InvalidArgument;
    }

    let nodes_per_group = match validate_group_batch_capacity(nodes_per_group) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let output_len = match group_batch_output_len(group_count, nodes_per_group) {
        Ok(value) => value,
        Err(status) => return status,
    };
    if output_len > 0 && out_buf.is_null() {
        set_last_error("null group batch output pointer");
        return StatusCode::InvalidArgument;
    }

    let groups = match unsafe {
        read_group_batch_names(
            group_bytes,
            group_bytes_len,
            group_offsets,
            group_lens,
            group_count,
        )
    } {
        Ok(groups) => groups,
        Err(status) => return status,
    };

    let out_counts = unsafe { std::slice::from_raw_parts_mut(out_counts, group_count) };
    out_counts.fill(0);
    let out_buf = if output_len == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(out_buf, output_len) }
    };

    let mut group_to_queries: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, group) in groups.iter().enumerate() {
        group_to_queries
            .entry(group.clone())
            .or_default()
            .push(index);
    }

    match with_world(|world| {
        for entity in world.entities(IncludeInactive) {
            if !acacia_node::is_node_entity(world, entity) {
                continue;
            }
            let Some(node_groups) = world.get_component::<NodeGroups>(entity) else {
                continue;
            };

            for group in &node_groups.0 {
                let Some(query_indices) = group_to_queries.get(group.as_str()) else {
                    continue;
                };
                for &query_index in query_indices {
                    let total = out_counts[query_index];
                    if nodes_per_group > 0 && (total as usize) < nodes_per_group {
                        let output_index = query_index * nodes_per_group + total as usize;
                        out_buf[output_index] = FfiEntity::from(entity);
                    }
                    out_counts[query_index] = total.saturating_add(1);
                }
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
