use acacia_ecs::tags::{GameTag, Name};
use acacia_ecs::{IncludeInactive, Parent};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{read_utf8, require_non_blank};

/// Find the first user-facing Node whose `Name` component matches.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_name(name_ptr: *const u8, name_len: i32) -> FfiEntity {
    let name = match (unsafe { read_utf8(name_ptr, name_len, "name") })
        .and_then(|value| require_non_blank(value, "name"))
    {
        Ok(value) => value,
        Err(_) => return FfiEntity(0),
    };

    with_world(|world| {
        for entity in world.entities(IncludeInactive) {
            if !acacia_node::is_node_entity(world, entity) {
                continue;
            }
            if world
                .get_component::<Name>(entity)
                .is_some_and(|component| component.0 == name.as_str())
            {
                return FfiEntity::from(entity);
            }
        }

        FfiEntity(0)
    })
    .unwrap_or(FfiEntity(0))
}

/// Find all user-facing Nodes whose `GameTag` component matches.
///
/// Returns the total number of matching Nodes. If `out_buf` is non-null, writes
/// up to `buf_len` entity handles into it.
///
/// # Safety
///
/// `tag_ptr` must point to valid UTF-8 bytes of length `tag_len`.
/// `out_buf` must point to at least `buf_len` writable entity slots, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_tag(
    tag_ptr: *const u8,
    tag_len: i32,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if buf_len < 0 {
        set_last_error("invalid tag output buffer length");
        return 0;
    }

    let tag = match (unsafe { read_utf8(tag_ptr, tag_len, "tag") })
        .and_then(|value| require_non_blank(value, "tag"))
    {
        Ok(value) => value,
        Err(_) => return 0,
    };

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.entities(IncludeInactive) {
            if !acacia_node::is_node_entity(world, entity) {
                continue;
            }
            if world
                .get_component::<GameTag>(entity)
                .is_some_and(|component| component.0 == tag.as_str())
            {
                if !out_buf.is_null() && count < buf_len {
                    unsafe {
                        *out_buf.add(count as usize) = FfiEntity::from(entity);
                    }
                }
                count += 1;
            }
        }

        count
    })
    .unwrap_or(0)
}

/// Find a live user-facing Node by stable UUID.
///
/// # Safety
///
/// `node_id_ptr` must point to 16 valid bytes. `out_entity` must point to
/// valid storage for one `FfiEntity`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_id(
    node_id_ptr: *const u8,
    out_entity: *mut FfiEntity,
) -> StatusCode {
    if node_id_ptr.is_null() || out_entity.is_null() {
        set_last_error("null node_id or out_entity pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(node_id_ptr, 16) };
    let node_id = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    if node_id.is_nil() {
        set_last_error("node id cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let Some(entity) = world.lookup_by_id(node_id) else {
            set_last_error("node id not found");
            return StatusCode::ComponentNotFound;
        };
        if !acacia_node::is_node_entity(world, entity) {
            set_last_error("entity for id is not a node");
            return StatusCode::InvalidArgument;
        }

        unsafe {
            *out_entity = FfiEntity::from(entity);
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

/// Get the number of live root Nodes.
#[no_mangle]
pub extern "C" fn acacia_node_get_root_count() -> i32 {
    with_world(|world| {
        world
            .entities(IncludeInactive)
            .filter(|&entity| {
                acacia_node::is_node_entity(world, entity)
                    && world.get_component::<Parent>(entity).is_none()
            })
            .count() as i32
    })
    .unwrap_or_default()
}

/// Write live root Nodes into `out_buf`.
///
/// Returns the total root count. If `out_buf` is non-null, writes up to
/// `buf_len` entity handles.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable entity slots, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_get_roots(out_buf: *mut FfiEntity, buf_len: i32) -> i32 {
    if buf_len < 0 {
        return 0;
    }

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.entities(IncludeInactive) {
            if !acacia_node::is_node_entity(world, entity)
                || world.get_component::<Parent>(entity).is_some()
            {
                continue;
            }

            if !out_buf.is_null() && count < buf_len {
                unsafe {
                    *out_buf.add(count as usize) = FfiEntity::from(entity);
                }
            }
            count += 1;
        }

        count
    })
    .unwrap_or_default()
}
