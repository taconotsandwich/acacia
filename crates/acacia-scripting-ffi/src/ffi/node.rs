use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use dashmap::DashMap;

use acacia_ecs::tags::{GameTag, Name};
use acacia_ecs::Parent;
use acacia_node::{LoadedNodeOwner, NodeLoadOperation};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

static NODE_LOAD_OPS: OnceLock<DashMap<u64, NodeLoadOperation>> = OnceLock::new();

fn node_load_ops() -> &'static DashMap<u64, NodeLoadOperation> {
    NODE_LOAD_OPS.get_or_init(DashMap::new)
}

#[derive(Clone)]
struct NodeGroups(Vec<String>);

impl acacia_ecs::Component for NodeGroups {
    fn name() -> &'static str {
        "NodeGroups"
    }
}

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
        for entity in world.all_entities() {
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
        for entity in world.all_entities() {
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

/// Load a node synchronously by path and return its root entity.
///
/// On success, writes the root entity to `out_root_entity` and the 16-byte
/// loaded node UUID to `out_node_id`.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
/// `path_len` must be non-negative.
/// `out_root_entity` must point to valid storage for one `FfiEntity`.
/// `out_node_id` must point to a 16-byte buffer.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_load(
    path_ptr: *const u8,
    path_len: i32,
    out_root_entity: *mut FfiEntity,
    out_node_id: *mut u8,
) -> StatusCode {
    if path_ptr.is_null() || path_len < 0 || out_root_entity.is_null() || out_node_id.is_null() {
        set_last_error("invalid path, out_root_entity, or out_node_id");
        return StatusCode::InvalidArgument;
    }

    let path_slice = std::slice::from_raw_parts(path_ptr, path_len as usize);
    let path_str = match std::str::from_utf8(path_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("path is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if path_str.trim().is_empty() {
        set_last_error("path cannot be empty");
        return StatusCode::InvalidArgument;
    }

    let toml_str = match acacia_node::read_node_file(Path::new(path_str)) {
        Ok(s) => s,
        Err(e) => {
            set_last_error(&format!("failed to read node file: {e}"));
            return StatusCode::InternalError;
        }
    };

    match with_world_mut(|world| {
        let tree_id = match acacia_node::peek_node_id(&toml_str) {
            Ok(id) => id,
            Err(e) => {
                set_last_error(&format!("node header parse failed: {e}"));
                return StatusCode::InvalidArgument;
            }
        };
        let manager = match world.get_resource::<acacia_node::LoadedNodeRegistry>() {
            Some(manager) => manager,
            None => {
                set_last_error("loaded node registry not found");
                return StatusCode::InternalError;
            }
        };
        if manager.is_loaded(tree_id) {
            set_last_error(&format!("duplicate node ID: {tree_id}"));
            return StatusCode::InvalidArgument;
        }

        let registry = match world.remove_resource::<acacia_node::NodeComponentRegistry>() {
            Some(r) => r,
            None => {
                set_last_error("NodeComponentRegistry not found");
                return StatusCode::InternalError;
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_node::load_node(world, &registry, &toml_str)
        }));
        world.insert_resource(registry);
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                set_last_error("node load panicked");
                return StatusCode::InternalError;
            }
        };
        match result {
            Ok(load_result) => {
                let Some(&root) = load_result.root_entities.first() else {
                    set_last_error("loaded node has no root entity");
                    return StatusCode::InternalError;
                };

                acacia_node::mark_node_entities(world, &load_result.all_entities);
                world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
                for &entity in &load_result.all_entities {
                    world.add_component(entity, LoadedNodeOwner(load_result.node_id));
                }

                let mut manager = match world.remove_resource::<acacia_node::LoadedNodeRegistry>() {
                    Some(m) => m,
                    None => {
                        set_last_error("loaded node registry not found");
                        return StatusCode::InternalError;
                    }
                };

                manager.register_node(acacia_node::LoadedNode {
                    node_id: load_result.node_id,
                    name: load_result.node_name,
                    path: path_str.to_string(),
                    root_entities: load_result.root_entities,
                });
                world.insert_resource(manager);

                *out_root_entity = FfiEntity::from(root);
                let uuid_bytes = load_result.node_id.as_bytes();
                std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_node_id, 16);

                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("node load failed: {e}"));
                StatusCode::InternalError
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

/// Begin loading a node asynchronously by path.
///
/// Returns a non-zero operation handle on success, or 0 on error.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
/// `path_len` must be non-negative.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_load_async(path_ptr: *const u8, path_len: i32) -> u64 {
    if path_ptr.is_null() || path_len < 0 {
        set_last_error("invalid path pointer or length");
        return 0;
    }

    let path_slice = std::slice::from_raw_parts(path_ptr, path_len as usize);
    let path_str = match std::str::from_utf8(path_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("path is not valid UTF-8");
            return 0;
        }
    };
    if path_str.trim().is_empty() {
        set_last_error("path cannot be empty");
        return 0;
    }

    let op = match with_world_mut(|world| acacia_node::load_node_async(world, path_str)) {
        Some(op) => op,
        None => return 0,
    };

    let handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
    node_load_ops().insert(handle, op);
    handle
}

/// Unload a loaded node by its 16-byte UUID.
///
/// # Safety
///
/// `node_id_ptr` must point to 16 valid bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_unload(node_id_ptr: *const u8) -> StatusCode {
    if node_id_ptr.is_null() {
        set_last_error("null node_id pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = std::slice::from_raw_parts(node_id_ptr, 16);
    let node_id = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    if node_id.is_nil() {
        set_last_error("node id cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        if acacia_node::unload_node(world, node_id) {
            StatusCode::Ok
        } else {
            set_last_error("node is not loaded or unload is already pending");
            StatusCode::InvalidArgument
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the number of currently loaded nodes.
#[no_mangle]
pub extern "C" fn acacia_node_get_loaded_count() -> i32 {
    with_world_mut(|world| {
        let manager = world.resource::<acacia_node::LoadedNodeRegistry>();
        manager.loaded_nodes().len() as i32
    })
    .unwrap_or_default()
}

/// Write the UUIDs of all loaded nodes into `out_buf`.
/// Each UUID is 16 bytes in RFC 4122 byte order.
/// Returns the number of UUIDs written, or -1 on error.
///
/// # Safety
///
/// `out_buf` must point to a buffer of at least `buf_capacity` bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_get_loaded_ids(out_buf: *mut u8, buf_capacity: i32) -> i32 {
    if out_buf.is_null() || buf_capacity < 0 {
        return -1;
    }

    with_world_mut(|world| {
        let manager = world.resource::<acacia_node::LoadedNodeRegistry>();
        let nodes = manager.loaded_nodes();
        let max_ids = buf_capacity as usize / 16;
        let mut written = 0;

        for (_, node) in nodes.iter() {
            if written >= max_ids {
                break;
            }
            let uuid_bytes = node.node_id.as_bytes();
            let offset = written * 16;
            std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_buf.add(offset), 16);
            written += 1;
        }

        written as i32
    })
    .unwrap_or(-1)
}

/// Get the node ID of a node load operation.
/// Writes 16 bytes to `out` if the node ID is available.
/// Returns `StatusCode::Ok` if written, `StatusCode::NotFound` if not yet available.
///
/// # Safety
///
/// `out` must point to a 16-byte buffer.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_load_get_node_id(handle: u64, out: *mut u8) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match node_load_ops().get(&handle) {
        Some(op) => match op.node_id() {
            Some(id) => {
                let bytes = id.as_bytes();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, 16);
                StatusCode::Ok
            }
            None => {
                set_last_error("node ID not yet available");
                StatusCode::ComponentNotFound
            }
        },
        None => {
            set_last_error("invalid node load operation handle");
            StatusCode::InvalidArgument
        }
    }
}

/// Get the root entity for a loaded node.
///
/// # Safety
///
/// `node_id_ptr` must point to 16 valid bytes.
/// `out_root_entity` must point to valid storage for one `FfiEntity`.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_load_get_root(
    node_id_ptr: *const u8,
    out_root_entity: *mut FfiEntity,
) -> StatusCode {
    if node_id_ptr.is_null() || out_root_entity.is_null() {
        set_last_error("null node_id or out_root_entity pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = std::slice::from_raw_parts(node_id_ptr, 16);
    let node_id = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    if node_id.is_nil() {
        set_last_error("node id cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let manager = world.resource::<acacia_node::LoadedNodeRegistry>();
        let Some(loaded) = manager.get_node(node_id) else {
            set_last_error("node not loaded");
            return StatusCode::ComponentNotFound;
        };
        let Some(&root) = loaded.root_entities.first() else {
            set_last_error("loaded node has no root");
            return StatusCode::ComponentNotFound;
        };
        *out_root_entity = FfiEntity::from(root);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the progress (0.0 to 1.0) of a node load operation.
#[no_mangle]
pub extern "C" fn acacia_node_load_progress(handle: u64) -> f32 {
    node_load_ops()
        .get(&handle)
        .map(|op| op.progress())
        .unwrap_or(0.0)
}

/// Check if a node load operation is ready for activation.
/// Returns 1 if ready, 0 if not.
#[no_mangle]
pub extern "C" fn acacia_node_load_is_ready(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_ready() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Check if a node load operation is complete.
/// Returns 1 if complete, 0 if not.
#[no_mangle]
pub extern "C" fn acacia_node_load_is_complete(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_complete() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Allow activation of a ready node load operation, queuing the node swap.
/// Returns `StatusCode::Ok` if successfully queued, error otherwise.
#[no_mangle]
pub extern "C" fn acacia_node_load_allow_activation(handle: u64) -> StatusCode {
    match node_load_ops().get(&handle) {
        Some(op) => {
            if op.allow_activation() {
                StatusCode::Ok
            } else {
                set_last_error("operation not in Ready state");
                StatusCode::InvalidArgument
            }
        }
        None => {
            set_last_error("invalid node load operation handle");
            StatusCode::InvalidArgument
        }
    }
}

/// Cancel a node load operation. Releases the handle.
/// Returns `StatusCode::Ok` if cancelled, error if already complete.
#[no_mangle]
pub extern "C" fn acacia_node_load_cancel(handle: u64) -> StatusCode {
    match node_load_ops().remove(&handle) {
        Some((_, op)) => {
            op.cancel();
            StatusCode::Ok
        }
        None => {
            set_last_error("invalid node load operation handle");
            StatusCode::InvalidArgument
        }
    }
}

/// Dispose a node load operation handle, removing it from tracking.
#[no_mangle]
pub extern "C" fn acacia_node_load_dispose(handle: u64) -> StatusCode {
    match node_load_ops().remove(&handle) {
        Some(_) => StatusCode::Ok,
        None => {
            set_last_error("invalid node load operation handle");
            StatusCode::InvalidArgument
        }
    }
}

/// Clone a node and its entire subtree at runtime.
///
/// `source_entity`: the entity to clone.
/// `parent_entity`: the parent for the cloned root (ignored if `has_parent == 0`).
/// `has_parent`: non-zero if `parent_entity` should be used.
/// `pos_x`, `pos_y`, `pos_z`: 3D position override (ignored if `has_transform_3d == 0`).
/// `rot_x`, `rot_y`, `rot_z`, `rot_w`: 3D rotation override (ignored if `has_transform_3d == 0`).
/// `has_transform_3d`: non-zero to apply the 3D position/rotation override.
/// `out_entity`: receives the cloned root entity on success.
///
/// # Safety
///
/// `out_entity` must point to a valid `FfiEntity`-sized location.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_clone(
    source_entity: acacia_scripting_core::FfiEntity,
    parent_entity: acacia_scripting_core::FfiEntity,
    has_parent: u8,
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    rot_x: f32,
    rot_y: f32,
    rot_z: f32,
    rot_w: f32,
    has_transform_3d: u8,
    out_entity: *mut acacia_scripting_core::FfiEntity,
) -> acacia_scripting_core::StatusCode {
    use acacia_core::Entity;
    use acacia_scripting_core::{FfiEntity, StatusCode};

    if out_entity.is_null() {
        set_last_error("null out_entity pointer");
        return StatusCode::InvalidArgument;
    }

    if has_transform_3d != 0 {
        let values = [pos_x, pos_y, pos_z, rot_x, rot_y, rot_z, rot_w];
        if values.iter().any(|value| !value.is_finite()) {
            set_last_error("clone transform must contain only finite values");
            return StatusCode::InvalidArgument;
        }
        let rotation_length_squared = rot_x * rot_x + rot_y * rot_y + rot_z * rot_z + rot_w * rot_w;
        if !rotation_length_squared.is_finite() || rotation_length_squared <= 0.0 {
            set_last_error("clone rotation must not be zero");
            return StatusCode::InvalidArgument;
        }
    }

    let source: Entity = source_entity.into();

    let parent = if has_parent != 0 {
        Some(Entity::from(parent_entity))
    } else {
        None
    };

    let transform = if has_transform_3d != 0 {
        Some((
            glam::Vec3::new(pos_x, pos_y, pos_z),
            glam::Quat::from_xyzw(rot_x, rot_y, rot_z, rot_w),
        ))
    } else {
        None
    };

    match with_world_mut(|world| {
        if !acacia_node::is_node_entity(world, source) {
            set_last_error("source entity is not a node");
            return StatusCode::InvalidArgument;
        }

        if let Some(parent) = parent {
            if !acacia_node::is_node_entity(world, parent) {
                set_last_error("parent entity is not a node");
                return StatusCode::InvalidArgument;
            }

            // The clone inherits the source root's dimension marker, so validate
            // the (cloned-root, destination-parent) edge against the strict
            // hierarchy rules before cloning -- no orphaned clone is ever left
            // behind on a violation. Markers are authoritative.
            if let (Some(child_d), Some(parent_d)) = (
                acacia_node::node_dimension(world, source),
                acacia_node::node_dimension(world, parent),
            ) {
                if acacia_node::validate_dimension_edge_kinds(child_d, parent_d).is_err() {
                    set_last_error(&format!(
                        "cannot attach a cloned {} node under a {} parent",
                        child_d.as_serialized_key(),
                        parent_d.as_serialized_key()
                    ));
                    return StatusCode::DimensionMismatch;
                }
            }
        }

        match world.clone_entity_recursive(source, parent, transform) {
            Some(cloned) => {
                acacia_node::mark_node_subtree(world, cloned);
                acacia_node::remove_loaded_node_owner_subtree(world, cloned);
                unsafe { *out_entity = FfiEntity::from(cloned) };
                StatusCode::Ok
            }
            None => {
                set_last_error("source entity is not alive");
                StatusCode::InvalidArgument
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::tags::{GameTag, Name};
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_node_world() -> World {
        clear_world_ptr();
        let mut world = World::new();
        acacia_node::register_node_runtime_components(&mut world);
        world.insert_resource(acacia_node::LoadedNodeRegistry::new());
        world
    }

    /// Create a 3D node through the FFI export under test, asserting it succeeds.
    fn create_3d_node_ffi() -> FfiEntity {
        acacia_node_create_with_dimension(acacia_node::NodeDimension::D3.as_u8())
    }

    fn add_loaded_graph(world: &mut World) -> (FfiEntity, FfiEntity, uuid::Uuid) {
        let root = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
        let child = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
        world.set_parent(child, root);

        let node_id = uuid::Uuid::new_v4();
        world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
        world.add_component(root, LoadedNodeOwner(node_id));
        world.add_component(child, LoadedNodeOwner(node_id));
        world
            .resource_mut::<acacia_node::LoadedNodeRegistry>()
            .register_node(acacia_node::LoadedNode {
                node_id,
                name: "Loaded".to_string(),
                path: "loaded.acacia".to_string(),
                root_entities: vec![root],
            });

        (FfiEntity::from(root), FfiEntity::from(child), node_id)
    }

    #[test]
    fn node_create_without_world_returns_null_entity() {
        clear_world_ptr();
        let entity = create_3d_node_ffi();
        assert_eq!(entity, FfiEntity(0));
    }

    #[test]
    fn node_create_marks_entity_as_node() {
        let mut world = setup_node_world();
        assert!(set_world_ptr(&mut world as *mut World));

        let entity = create_3d_node_ffi();

        assert_ne!(entity, FfiEntity(0));
        assert_eq!(acacia_node_is_node(entity), FfiBool::TRUE);
        clear_world_ptr();
    }

    #[test]
    fn node_create_with_dimension_rejects_invalid_code() {
        let mut world = setup_node_world();
        assert!(set_world_ptr(&mut world as *mut World));

        let entity = acacia_node_create_with_dimension(99);

        assert_eq!(entity, FfiEntity(0));
        clear_world_ptr();
    }

    #[test]
    fn node_is_node_rejects_raw_live_entity() {
        let mut world = setup_node_world();
        let raw = world.spawn();
        assert!(set_world_ptr(&mut world as *mut World));

        assert_eq!(acacia_node_is_node(FfiEntity::from(raw)), FfiBool::FALSE);
        clear_world_ptr();
    }

    #[test]
    fn node_get_loaded_root_id_only_accepts_loaded_root() {
        let mut world = setup_node_world();
        let (root, child, node_id) = add_loaded_graph(&mut world);
        assert!(set_world_ptr(&mut world as *mut World));

        let mut out = [0u8; 16];
        let root_status = unsafe { acacia_node_get_loaded_root_id(root, out.as_mut_ptr()) };
        let child_status = unsafe { acacia_node_get_loaded_root_id(child, out.as_mut_ptr()) };

        assert_eq!(root_status, StatusCode::Ok);
        assert_eq!(&out, node_id.as_bytes());
        assert_eq!(child_status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_node_is_loaded_root(root), FfiBool::TRUE);
        assert_eq!(acacia_node_is_loaded_root(child), FfiBool::FALSE);
        clear_world_ptr();
    }

    #[test]
    fn node_unload_rejects_duplicate_request() {
        let mut world = setup_node_world();
        let (_root, _child, node_id) = add_loaded_graph(&mut world);
        assert!(set_world_ptr(&mut world as *mut World));

        let first = unsafe { acacia_node_unload(node_id.as_bytes().as_ptr()) };
        let second = unsafe { acacia_node_unload(node_id.as_bytes().as_ptr()) };

        assert_eq!(first, StatusCode::Ok);
        assert_eq!(second, StatusCode::InvalidArgument);
        clear_world_ptr();
    }

    #[test]
    fn node_destroy_recursive_destroys_children() {
        let mut world = setup_node_world();
        let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        world.set_parent(child, root);
        assert!(set_world_ptr(&mut world as *mut World));

        let status = acacia_node_destroy(FfiEntity::from(root));
        clear_world_ptr();

        assert_eq!(status, StatusCode::Ok);
        assert!(!world.is_alive(root));
        assert!(!world.is_alive(child));
    }

    #[test]
    fn node_destroy_rejects_raw_entity() {
        let mut world = setup_node_world();
        let raw = world.spawn();
        assert!(set_world_ptr(&mut world as *mut World));

        let status = acacia_node_destroy(FfiEntity::from(raw));
        clear_world_ptr();

        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(world.is_alive(raw));
    }

    #[test]
    fn node_destroy_rejects_loaded_root() {
        let mut world = setup_node_world();
        let (root, _child, _node_id) = add_loaded_graph(&mut world);
        assert!(set_world_ptr(&mut world as *mut World));

        let status = acacia_node_destroy(root);
        clear_world_ptr();

        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(world.is_alive(acacia_core::Entity::from(root)));
    }

    #[test]
    fn node_destroy_batch_recursively_destroys_nodes() {
        let mut world = setup_node_world();
        let first = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let first_child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let second = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        world.set_parent(first_child, first);
        assert!(set_world_ptr(&mut world as *mut World));

        let entities = [FfiEntity::from(first), FfiEntity::from(second)];
        let mut statuses = [StatusCode::InternalError; 2];
        let status =
            unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 2) };
        clear_world_ptr();

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);
        assert!(!world.is_alive(first));
        assert!(!world.is_alive(first_child));
        assert!(!world.is_alive(second));
    }

    #[test]
    fn node_destroy_batch_reports_partial_statuses() {
        let mut world = setup_node_world();
        let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let raw = world.spawn();
        let dead = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        world.despawn(dead);
        let (loaded_root, _child, _node_id) = add_loaded_graph(&mut world);
        assert!(set_world_ptr(&mut world as *mut World));

        let entities = [
            FfiEntity::from(node),
            FfiEntity::from(raw),
            FfiEntity::from(dead),
            loaded_root,
        ];
        let mut statuses = [StatusCode::Ok; 4];
        let status = unsafe {
            acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), entities.len())
        };
        clear_world_ptr();

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            statuses,
            [
                StatusCode::Ok,
                StatusCode::InvalidArgument,
                StatusCode::EntityDead,
                StatusCode::InvalidArgument,
            ]
        );
        assert!(!world.is_alive(node));
        assert!(world.is_alive(raw));
        assert!(world.is_alive(acacia_core::Entity::from(loaded_root)));
    }

    #[test]
    fn node_destroy_batch_validates_pointer_and_world() {
        clear_world_ptr();
        assert_eq!(
            unsafe { acacia_node_destroy_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
        let mut statuses = [StatusCode::Ok];
        assert_eq!(
            unsafe { acacia_node_destroy_batch(std::ptr::null(), statuses.as_mut_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        let entities = [FfiEntity(1)];
        assert_eq!(
            unsafe { acacia_node_destroy_batch(entities.as_ptr(), statuses.as_mut_ptr(), 1) },
            StatusCode::InternalError
        );
        assert_eq!(statuses[0], StatusCode::InvalidArgument);
    }

    #[test]
    fn node_destroy_deferred_schedules_current_subtree() {
        let mut world = setup_node_world();
        let root = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        world.set_parent(child, root);
        assert!(set_world_ptr(&mut world as *mut World));

        let status = acacia_node_destroy_deferred(FfiEntity::from(root), 0.25);
        assert_eq!(status, StatusCode::Ok);
        assert!(world.is_alive(root));
        assert!(world.is_alive(child));

        world.tick_delayed_destroys(0.25);
        clear_world_ptr();

        assert!(!world.is_alive(root));
        assert!(!world.is_alive(child));
    }

    #[test]
    fn node_destroy_deferred_rejects_invalid_delay_before_world_access() {
        clear_world_ptr();

        assert_eq!(
            acacia_node_destroy_deferred(FfiEntity(1), f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_node_destroy_deferred(FfiEntity(1), -0.01),
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn node_clone_strips_loaded_owner_from_clone() {
        let mut world = setup_node_world();
        let (root, _child, _node_id) = add_loaded_graph(&mut world);
        assert!(set_world_ptr(&mut world as *mut World));

        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                root,
                FfiEntity(0),
                0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0,
                &mut out as *mut FfiEntity,
            )
        };
        clear_world_ptr();

        assert_eq!(status, StatusCode::Ok);
        let cloned = acacia_core::Entity::from(out);
        assert!(acacia_node::is_node_entity(&world, cloned));
        assert!(world.get_component::<LoadedNodeOwner>(cloned).is_none());
        assert!(acacia_node::loaded_node_id_for_root(&world, cloned).is_none());

        let cloned_child = world
            .get_component::<acacia_ecs::hierarchy::Children>(cloned)
            .and_then(|children| children.0.first().copied())
            .expect("clone should preserve child hierarchy");
        assert!(world
            .get_component::<LoadedNodeOwner>(cloned_child)
            .is_none());
    }

    fn clone_under(source: FfiEntity, parent: FfiEntity) -> (StatusCode, FfiEntity) {
        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                source,
                parent,
                1, // has_parent
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0, // has_transform_3d
                &mut out as *mut FfiEntity,
            )
        };
        (status, out)
    }

    /// Cloning a 3D node under a 2D parent is rejected with DimensionMismatch
    /// and leaves no orphaned clone behind.
    #[test]
    fn node_clone_under_mismatched_parent_rejected_no_orphan() {
        let mut world = setup_node_world();
        let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D2);
        let before = world.alive_count();
        assert!(set_world_ptr(&mut world as *mut World));

        let (status, out) = clone_under(FfiEntity::from(source), FfiEntity::from(parent));
        clear_world_ptr();

        assert_eq!(status, StatusCode::DimensionMismatch);
        assert_eq!(out, FfiEntity(0), "no clone entity returned");
        assert_eq!(
            world.alive_count(),
            before,
            "a rejected clone must not leave an orphan entity"
        );
    }

    /// Cloning a 3D node under a general parent is rejected (general parents
    /// accept only general children).
    #[test]
    fn node_clone_dimensional_under_general_rejected() {
        let mut world = setup_node_world();
        let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
        let before = world.alive_count();
        assert!(set_world_ptr(&mut world as *mut World));

        let (status, _out) = clone_under(FfiEntity::from(source), FfiEntity::from(parent));
        clear_world_ptr();

        assert_eq!(status, StatusCode::DimensionMismatch);
        assert_eq!(world.alive_count(), before);
    }

    /// Cloning a 3D node under a 3D parent (same dimension) succeeds, and a
    /// general node clones under any parent.
    #[test]
    fn node_clone_valid_edges_allowed() {
        let mut world = setup_node_world();
        let d3_source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let d3_parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let general_source =
            acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
        assert!(set_world_ptr(&mut world as *mut World));

        let (d3_status, d3_out) =
            clone_under(FfiEntity::from(d3_source), FfiEntity::from(d3_parent));
        assert_eq!(d3_status, StatusCode::Ok);
        assert_ne!(d3_out, FfiEntity(0));

        // A general node clones under a 3D parent.
        let (general_status, general_out) =
            clone_under(FfiEntity::from(general_source), FfiEntity::from(d3_parent));
        assert_eq!(general_status, StatusCode::Ok);
        assert_ne!(general_out, FfiEntity(0));

        clear_world_ptr();
    }

    /// Cloning a 2D node (no 3D transform override) preserves the source's 2D
    /// local transform on the clone. Pose plumbing is dimension-aware: the 3D
    /// override path is never taken for a 2D root.
    #[test]
    fn node_clone_2d_preserves_2d_transform() {
        use acacia_ecs::transform2d::LocalTransform2D;
        use glam::Vec2;

        let mut world = setup_node_world();
        let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D2);
        let local = LocalTransform2D {
            position: Vec2::new(3.0, -7.0),
            rotation: 1.25,
            scale: Vec2::new(2.0, 0.5),
        };
        world.add_component(source, local);
        assert!(set_world_ptr(&mut world as *mut World));

        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                FfiEntity::from(source),
                FfiEntity(0),
                0, // has_parent
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0, // has_transform_3d: never set for a 2D clone
                &mut out as *mut FfiEntity,
            )
        };
        clear_world_ptr();

        assert_eq!(status, StatusCode::Ok);
        let cloned = acacia_core::Entity::from(out);
        assert_eq!(
            acacia_node::node_dimension(&world, cloned),
            Some(acacia_node::NodeDimension::D2)
        );
        let cloned_local = world
            .get_component::<LocalTransform2D>(cloned)
            .copied()
            .expect("2D clone keeps its 2D local transform");
        assert_eq!(cloned_local, local);
        assert!(
            world
                .get_component::<acacia_ecs::transform3d::LocalTransform3D>(cloned)
                .is_none(),
            "a 2D clone carries no 3D transform"
        );
    }

    /// Cloning a general node yields a general clone with no transform component of
    /// any kind -- there is no pose to clone or override.
    #[test]
    fn node_clone_general_has_no_transforms() {
        let mut world = setup_node_world();
        let source = acacia_node::create_node(&mut world, acacia_node::NodeDimension::General);
        assert!(set_world_ptr(&mut world as *mut World));

        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                FfiEntity::from(source),
                FfiEntity(0),
                0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0,
                &mut out as *mut FfiEntity,
            )
        };
        clear_world_ptr();

        assert_eq!(status, StatusCode::Ok);
        let cloned = acacia_core::Entity::from(out);
        assert_eq!(
            acacia_node::node_dimension(&world, cloned),
            Some(acacia_node::NodeDimension::General)
        );
        assert!(
            world
                .get_component::<acacia_ecs::transform3d::LocalTransform3D>(cloned)
                .is_none(),
            "a general clone carries no 3D transform"
        );
        assert!(
            world
                .get_component::<acacia_ecs::transform2d::LocalTransform2D>(cloned)
                .is_none(),
            "a general clone carries no 2D transform"
        );
    }

    #[test]
    fn node_find_by_name_skips_raw_entities() {
        let mut world = setup_node_world();
        let raw = world.spawn();
        world.add_component(raw, Name::new("Target"));
        assert!(set_world_ptr(&mut world as *mut World));
        let node = create_3d_node_ffi();
        let node_entity = acacia_core::Entity::from(node);
        world.add_component(node_entity, Name::new("Target"));

        let found = unsafe { acacia_node_find_by_name(b"Target".as_ptr(), 6) };

        assert_eq!(found, node);
        clear_world_ptr();
    }

    #[test]
    fn node_find_by_name_rejects_invalid_search_text() {
        assert_eq!(
            unsafe { acacia_node_find_by_name(std::ptr::null(), 0) },
            FfiEntity(0)
        );
        assert_eq!(
            unsafe { acacia_node_find_by_name(b" ".as_ptr(), 1) },
            FfiEntity(0)
        );
    }

    #[test]
    fn node_find_by_tag_skips_raw_entities() {
        let mut world = setup_node_world();
        let raw = world.spawn();
        world.add_component(raw, GameTag::new("Enemy"));
        assert!(set_world_ptr(&mut world as *mut World));
        let node = create_3d_node_ffi();
        let node_entity = acacia_core::Entity::from(node);
        world.add_component(node_entity, GameTag::new("Enemy"));

        let mut out = [FfiEntity(0); 1];
        let count = unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), 1) };

        assert_eq!(count, 1);
        assert_eq!(out[0], node);
        clear_world_ptr();
    }

    #[test]
    fn node_find_by_tag_rejects_invalid_search_text_and_buffer_shape() {
        let mut out = [FfiEntity(0); 1];
        assert_eq!(
            unsafe { acacia_node_find_by_tag(std::ptr::null(), 0, out.as_mut_ptr(), 1) },
            0
        );
        assert_eq!(
            unsafe { acacia_node_find_by_tag(b" ".as_ptr(), 1, out.as_mut_ptr(), 1) },
            0
        );
        assert_eq!(
            unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), -1) },
            0
        );
    }

    #[test]
    fn node_groups_reject_blank_group_names() {
        let mut world = setup_node_world();
        let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        assert!(set_world_ptr(&mut world as *mut World));

        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(node), b" ".as_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_node_group_remove(FfiEntity::from(node), b" ".as_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_node_group_contains(FfiEntity::from(node), b" ".as_ptr(), 1) },
            FfiBool::FALSE
        );
        assert_eq!(
            unsafe { acacia_node_find_by_group(b" ".as_ptr(), 1, std::ptr::null_mut(), 0) },
            0
        );

        clear_world_ptr();
    }

    #[test]
    fn node_find_by_group_batch_counts_and_writes_fixed_stride() {
        let mut world = setup_node_world();
        let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let ally = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let raw = world.spawn();
        assert!(set_world_ptr(&mut world as *mut World));

        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(ally), b"Ally".as_ptr(), 4) },
            StatusCode::Ok
        );
        world.add_component(raw, NodeGroups(vec!["Enemy".to_string()]));

        let group_bytes = b"EnemyAllyEnemy";
        let offsets = [0, 5, 9];
        let lengths = [5, 4, 5];
        let mut out = [FfiEntity(0); 6];
        let mut counts = [0; 3];

        let status = unsafe {
            acacia_node_find_by_group_batch(
                group_bytes.as_ptr(),
                group_bytes.len() as i32,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                2,
                3,
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 1, 2]);
        assert_eq!(
            &out[0..2],
            &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
        );
        assert_eq!(out[2], FfiEntity::from(ally));
        assert_eq!(
            &out[4..6],
            &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
        );
        clear_world_ptr();
    }

    #[test]
    fn node_find_by_group_batch_supports_count_only() {
        let mut world = setup_node_world();
        let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        assert!(set_world_ptr(&mut world as *mut World));

        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );

        let group_bytes = b"EnemyGhost";
        let offsets = [0, 5];
        let lengths = [5, 5];
        let mut counts = [0; 2];
        let status = unsafe {
            acacia_node_find_by_group_batch(
                group_bytes.as_ptr(),
                group_bytes.len() as i32,
                offsets.as_ptr(),
                lengths.as_ptr(),
                std::ptr::null_mut(),
                counts.as_mut_ptr(),
                0,
                2,
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 0]);
        clear_world_ptr();
    }

    #[test]
    fn node_find_by_group_batch_reports_total_count_when_truncated() {
        let mut world = setup_node_world();
        let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
        assert!(set_world_ptr(&mut world as *mut World));

        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
            StatusCode::Ok
        );

        let mut out = [FfiEntity(0); 1];
        let mut counts = [0; 1];
        let status = unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                [0].as_ptr(),
                [5].as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2]);
        assert_eq!(out[0], FfiEntity::from(enemy_a));
        clear_world_ptr();
    }

    #[test]
    fn node_find_by_group_batch_rejects_invalid_inputs() {
        let mut world = setup_node_world();
        assert!(set_world_ptr(&mut world as *mut World));

        let offsets = [0];
        let lengths = [5];
        let mut counts = [0; 1];
        let mut out = [FfiEntity(0); 1];

        assert_eq!(
            unsafe {
                acacia_node_find_by_group_batch(
                    std::ptr::null(),
                    5,
                    offsets.as_ptr(),
                    lengths.as_ptr(),
                    out.as_mut_ptr(),
                    counts.as_mut_ptr(),
                    1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_node_find_by_group_batch(
                    b"Enemy".as_ptr(),
                    5,
                    offsets.as_ptr(),
                    lengths.as_ptr(),
                    out.as_mut_ptr(),
                    std::ptr::null_mut(),
                    1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_node_find_by_group_batch(
                    b"Enemy".as_ptr(),
                    5,
                    offsets.as_ptr(),
                    lengths.as_ptr(),
                    std::ptr::null_mut(),
                    counts.as_mut_ptr(),
                    1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_node_find_by_group_batch(
                    b"Enemy".as_ptr(),
                    5,
                    offsets.as_ptr(),
                    lengths.as_ptr(),
                    out.as_mut_ptr(),
                    counts.as_mut_ptr(),
                    -1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_node_find_by_group_batch(
                    b" ".as_ptr(),
                    1,
                    [0].as_ptr(),
                    [1].as_ptr(),
                    out.as_mut_ptr(),
                    counts.as_mut_ptr(),
                    1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn node_find_by_id_rejects_empty_id_before_world_access() {
        clear_world_ptr();
        let mut out = FfiEntity(0);
        let empty = uuid::Uuid::nil();

        let status = unsafe { acacia_node_find_by_id(empty.as_bytes().as_ptr(), &mut out) };

        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_null_ptr_returns_invalid_argument() {
        let mut root = FfiEntity(0);
        let mut out = [0u8; 16];
        let status = unsafe { acacia_node_load(std::ptr::null(), 0, &mut root, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_negative_len_returns_invalid_argument() {
        let path = "test";
        let mut root = FfiEntity(0);
        let mut out = [0u8; 16];
        let status = unsafe { acacia_node_load(path.as_ptr(), -1, &mut root, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_blank_path_returns_invalid_argument() {
        let path = " ";
        let mut root = FfiEntity(0);
        let mut out = [0u8; 16];
        let status = unsafe {
            acacia_node_load(
                path.as_ptr(),
                path.len() as i32,
                &mut root,
                out.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_null_out_returns_invalid_argument() {
        let path = "test.acacia";
        let status = unsafe {
            acacia_node_load(
                path.as_ptr(),
                path.len() as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_valid_returns_error_without_world() {
        let path = "Nodes/Main.acacia";
        let mut root = FfiEntity(0);
        let mut out = [0u8; 16];
        let status = unsafe {
            acacia_node_load(
                path.as_ptr(),
                path.len() as i32,
                &mut root,
                out.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn node_load_async_null_returns_zero() {
        let handle = unsafe { acacia_node_load_async(std::ptr::null(), 0) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_load_async_negative_len_returns_zero() {
        let path = "test";
        let handle = unsafe { acacia_node_load_async(path.as_ptr(), -1) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_load_async_blank_path_returns_zero() {
        let path = " ";
        let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_load_async_valid_returns_zero_without_world() {
        let path = "Nodes/Main.acacia";
        let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_unload_null_returns_invalid_argument() {
        let status = unsafe { acacia_node_unload(std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_unload_empty_id_returns_invalid_argument() {
        let id = uuid::Uuid::nil();
        let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_unload_without_world_returns_error() {
        let id = uuid::Uuid::new_v4();
        let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn node_get_loaded_count_without_world() {
        let count = acacia_node_get_loaded_count();
        assert_eq!(count, 0);
    }

    #[test]
    fn node_get_loaded_ids_null_returns_negative() {
        let count = unsafe { acacia_node_get_loaded_ids(std::ptr::null_mut(), 16) };
        assert_eq!(count, -1);
    }

    #[test]
    fn node_load_get_node_id_invalid_handle() {
        let mut out = [0u8; 16];
        let status = unsafe { acacia_node_load_get_node_id(99999, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_get_node_id_null_out() {
        let status = unsafe { acacia_node_load_get_node_id(99999, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_progress_invalid_handle() {
        let progress = acacia_node_load_progress(99999);
        assert_eq!(progress, 0.0);
    }

    #[test]
    fn node_load_is_ready_invalid_handle() {
        let ready = acacia_node_load_is_ready(99999);
        assert_eq!(ready, 0);
    }

    #[test]
    fn node_load_is_complete_invalid_handle() {
        let complete = acacia_node_load_is_complete(99999);
        assert_eq!(complete, 0);
    }

    #[test]
    fn node_load_allow_activation_invalid_handle() {
        let status = acacia_node_load_allow_activation(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_cancel_invalid_handle() {
        let status = acacia_node_load_cancel(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_load_dispose_invalid_handle_returns_invalid_argument() {
        let status = acacia_node_load_dispose(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_clone_null_out_returns_invalid_argument() {
        use acacia_scripting_core::FfiEntity;
        let status = unsafe {
            acacia_node_clone(
                FfiEntity(1),
                FfiEntity(0),
                0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_clone_rejects_invalid_transform_before_world_access() {
        use acacia_scripting_core::FfiEntity;
        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                FfiEntity(1),
                FfiEntity(0),
                0,
                f32::NAN,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                1,
                &mut out as *mut FfiEntity,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe {
            acacia_node_clone(
                FfiEntity(1),
                FfiEntity(0),
                0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1,
                &mut out as *mut FfiEntity,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn node_clone_without_world_returns_error() {
        use acacia_scripting_core::FfiEntity;
        let mut out = FfiEntity(0);
        let status = unsafe {
            acacia_node_clone(
                FfiEntity(1),
                FfiEntity(0),
                0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
                0,
                &mut out as *mut FfiEntity,
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }
}
