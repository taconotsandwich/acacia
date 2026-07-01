use acacia_ecs::tags::{GameTag, Name};
use acacia_ecs::Parent;
#[cfg(test)]
use acacia_node::LoadedNodeOwner;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

unsafe fn read_utf8(ptr: *const u8, len: i32, field: &str) -> Result<String, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error(&format!("invalid {field} pointer or length"));
        return Err(StatusCode::InvalidArgument);
    }

    let bytes = std::slice::from_raw_parts(ptr, len as usize);
    let value = std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("{field} is not valid UTF-8"));
        StatusCode::InvalidArgument
    })?;
    Ok(value.to_string())
}

fn require_non_blank(value: String, field: &str) -> Result<String, StatusCode> {
    if value.trim().is_empty() {
        set_last_error(&format!("{field} cannot be empty"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

/// Create a new user-facing Node entity with an explicit dimension.
///
/// `dimension` is the [`acacia_node::NodeDimension`] wire code: `0` general,
/// `1` 2D, `2` 3D. An out-of-range value sets the last error and returns a null
/// entity.
#[no_mangle]
pub extern "C" fn acacia_node_create_with_dimension(dimension: u8) -> FfiEntity {
    let Some(dimension) = acacia_node::NodeDimension::from_u8(dimension) else {
        set_last_error(&format!("invalid node dimension code: {dimension}"));
        return FfiEntity(0);
    };

    match with_world_mut(|world| FfiEntity::from(acacia_node::create_node(world, dimension))) {
        Some(entity) => entity,
        None => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
    }
}

/// Return the dimension marker of a node entity as a wire code.
///
/// Writes the [`acacia_node::NodeDimension`] code (`0` general, `1` 2D, `2` 3D)
/// to `out_dimension`. Fails if the entity is dead or carries no node-dimension
/// marker.
///
/// # Safety
///
/// `out_dimension` must point to a writable `u8`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_get_dimension(
    entity: FfiEntity,
    out_dimension: *mut u8,
) -> StatusCode {
    if out_dimension.is_null() {
        set_last_error("null out_dimension pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        match acacia_node::node_dimension(world, entity) {
            Some(dimension) => {
                unsafe { *out_dimension = dimension.as_u8() };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no node dimension marker");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return whether an entity is a valid user-facing Node.
#[no_mangle]
pub extern "C" fn acacia_node_is_node(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        FfiBool::from(acacia_node::is_node_entity(world, entity))
    }) {
        Some(value) => value,
        None => FfiBool::FALSE,
    }
}

/// Return whether an entity is the root of a loaded node graph.
#[no_mangle]
pub extern "C" fn acacia_node_is_loaded_root(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        FfiBool::from(acacia_node::loaded_node_id_for_root(world, entity).is_some())
    }) {
        Some(value) => value,
        None => FfiBool::FALSE,
    }
}

/// Get the loaded node UUID for a loaded root entity.
///
/// # Safety
///
/// `out_node_id` must point to a 16-byte buffer.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_get_loaded_root_id(
    entity: FfiEntity,
    out_node_id: *mut u8,
) -> StatusCode {
    if out_node_id.is_null() {
        set_last_error("null out_node_id pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let Some(node_id) = acacia_node::loaded_node_id_for_root(world, entity) else {
            set_last_error("entity is not a loaded root node");
            return StatusCode::ComponentNotFound;
        };

        let bytes = node_id.as_bytes();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_node_id, 16);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the stable UUID assigned to a live Node entity.
///
/// Assigns a UUID lazily if the node does not already have one.
///
/// # Safety
///
/// `out_node_id` must point to a 16-byte buffer.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_get_id(entity: FfiEntity, out_node_id: *mut u8) -> StatusCode {
    if out_node_id.is_null() {
        set_last_error("null out_node_id pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if !acacia_node::is_node_entity(world, entity) {
            set_last_error("entity is not a node");
            return StatusCode::InvalidArgument;
        }

        let id = world
            .get_entity_id(entity)
            .unwrap_or_else(|| world.assign_id(entity));
        std::ptr::copy_nonoverlapping(id.as_bytes().as_ptr(), out_node_id, 16);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn validate_runtime_destroy_node(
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

    if acacia_node::loaded_node_id_for_root(world, entity).is_some() {
        set_last_error("loaded root nodes must be unloaded with acacia_node_unload");
        return StatusCode::InvalidArgument;
    }

    StatusCode::Ok
}

/// Destroy a runtime node and its descendants.
#[no_mangle]
pub extern "C" fn acacia_node_destroy(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        let status = validate_runtime_destroy_node(world, entity);
        if status != StatusCode::Ok {
            return status;
        }

        world.despawn_recursive(entity);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Destroy runtime nodes and their descendants in a batch.
///
/// Each item follows scalar node-destroy validation. When `statuses` is
/// non-null, it receives one status per item. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is non-zero, `entities` must point to `count` readable
/// [`FfiEntity`] values. `statuses`, when non-null, must point to `count`
/// writable [`StatusCode`] values.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_destroy_batch(
    entities: *const FfiEntity,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null node destroy batch pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let mut status_slice = if statuses.is_null() {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts_mut(statuses, count) })
    };

    for i in 0..count {
        if let Some(statuses) = status_slice.as_mut() {
            statuses[i] = StatusCode::InvalidArgument;
        }
    }

    let Some(status) = with_world_mut(|world| {
        let mut first_error = StatusCode::Ok;
        for (i, entity) in entities.iter().copied().enumerate() {
            let entity = acacia_core::Entity::from(entity);
            let status = validate_runtime_destroy_node(world, entity);
            if status == StatusCode::Ok {
                world.despawn_recursive(entity);
            }

            if let Some(statuses) = status_slice.as_mut() {
                statuses[i] = status;
            }
            if first_error == StatusCode::Ok && status != StatusCode::Ok {
                first_error = status;
            }
        }
        first_error
    }) else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };

    status
}

/// Destroy a runtime node and its current descendants after a delay in seconds.
#[no_mangle]
pub extern "C" fn acacia_node_destroy_deferred(
    entity: FfiEntity,
    delay_seconds: f32,
) -> StatusCode {
    if !delay_seconds.is_finite() || delay_seconds < 0.0 {
        set_last_error("destroy delay must be finite and non-negative");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let entity = acacia_core::Entity::from(entity);
        let status = validate_runtime_destroy_node(world, entity);
        if status != StatusCode::Ok {
            return status;
        }

        if delay_seconds <= 0.0 {
            world.despawn_recursive(entity);
            return StatusCode::Ok;
        }

        let mut entities = vec![entity];
        entities.extend(world.collect_descendants(entity));
        for entity in entities {
            world.push_delayed_destroy(entity, delay_seconds);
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

/// Find the first user-facing Node whose `Name` component matches.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_find_by_name(name_ptr: *const u8, name_len: i32) -> FfiEntity {
    let name = match read_utf8(name_ptr, name_len, "name")
        .and_then(|value| require_non_blank(value, "name"))
    {
        Ok(value) => value,
        Err(_) => return FfiEntity(0),
    };

    with_world(|world| {
        for entity in world.all_entities() {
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

    let tag = match read_utf8(tag_ptr, tag_len, "tag")
        .and_then(|value| require_non_blank(value, "tag"))
    {
        Ok(value) => value,
        Err(_) => return 0,
    };

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.all_entities() {
            if !acacia_node::is_node_entity(world, entity) {
                continue;
            }
            if world
                .get_component::<GameTag>(entity)
                .is_some_and(|component| component.0 == tag.as_str())
            {
                if !out_buf.is_null() && count < buf_len {
                    *out_buf.add(count as usize) = FfiEntity::from(entity);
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

    let bytes = std::slice::from_raw_parts(node_id_ptr, 16);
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

        *out_entity = FfiEntity::from(entity);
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
            .all_entities()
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
        for entity in world.all_entities() {
            if !acacia_node::is_node_entity(world, entity)
                || world.get_component::<Parent>(entity).is_some()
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

mod clone;
mod groups;
mod load;

pub use clone::acacia_node_clone;
pub use groups::{
    acacia_node_find_by_group, acacia_node_find_by_group_batch, acacia_node_group_add,
    acacia_node_group_contains, acacia_node_group_remove,
};
pub use load::{
    acacia_node_get_loaded_count, acacia_node_get_loaded_ids, acacia_node_load,
    acacia_node_load_allow_activation, acacia_node_load_async, acacia_node_load_cancel,
    acacia_node_load_dispose, acacia_node_load_get_node_id, acacia_node_load_get_root,
    acacia_node_load_is_complete, acacia_node_load_is_ready, acacia_node_load_progress,
    acacia_node_unload,
};

#[cfg(test)]
use groups::NodeGroups;

#[cfg(test)]
mod tests;
