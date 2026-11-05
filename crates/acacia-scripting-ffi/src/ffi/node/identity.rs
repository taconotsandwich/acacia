use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

/// Create a new user-facing Node entity with an explicit dimension.
///
/// `dimension` is the [`acacia_node::NodeDimension`] wire code: `0` general,
/// `1` 2D, `2` 3D. An out-of-range value sets the last error and returns a null
/// entity.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_node_id, 16);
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

/// Get the stable UUID assigned to a live Node entity.
///
/// Assigns a UUID lazily if the node does not already have one. A node root
/// spawned earlier in the same script callback has no id until the spawn
/// applies at the flush, so it returns `NotReady` instead.
///
/// # Safety
///
/// `out_node_id` must point to a 16-byte buffer.
#[unsafe(no_mangle)]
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
        if script_commands::is_pending_node_root(world, entity) {
            set_last_error("node is still being spawned; read its id after this callback");
            return StatusCode::NotReady;
        }
        if !acacia_node::is_node_entity(world, entity) {
            set_last_error("entity is not a node");
            return StatusCode::InvalidArgument;
        }

        let id = world
            .get_entity_id(entity)
            .unwrap_or_else(|| world.assign_id(entity));
        unsafe {
            std::ptr::copy_nonoverlapping(id.as_bytes().as_ptr(), out_node_id, 16);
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
