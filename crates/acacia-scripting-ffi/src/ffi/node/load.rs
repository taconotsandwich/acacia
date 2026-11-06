use std::sync::OnceLock;

use dashmap::DashMap;

use acacia_node::{LoadedNodeOwner, NodeLoadOperation};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

static NODE_LOAD_OPS: OnceLock<DashMap<u64, NodeLoadOperation>> = OnceLock::new();

fn node_load_ops() -> &'static DashMap<u64, NodeLoadOperation> {
    NODE_LOAD_OPS.get_or_init(DashMap::new)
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
#[unsafe(no_mangle)]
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

    // SAFETY: the caller guarantees `path_ptr` points to `path_len` bytes; null
    // and negative lengths returned above.
    let path_slice = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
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

    let node_file = match std::fs::read(path_str)
        .map_err(acacia_node::NodeError::from)
        .and_then(|bytes| acacia_node::binary::read_binary(&bytes))
    {
        Ok(node_file) => node_file,
        Err(e) => {
            set_last_error(&format!("failed to read node file: {e}"));
            return StatusCode::InternalError;
        }
    };

    match with_world_mut(|world| {
        let tree_id = node_file.header.id;
        let manager = match world.get_resource::<acacia_node::LoadedNodeRegistry>() {
            Some(manager) => manager,
            None => {
                set_last_error("loaded node registry not found");
                return StatusCode::InternalError;
            }
        };
        let already_loaded = manager.is_loaded(tree_id);
        drop(manager);
        if already_loaded {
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
            acacia_node::load_node_file_into_world(world, &node_file)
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
                world.register_clonable_component::<LoadedNodeOwner>("LoadedNodeOwner");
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

                // SAFETY: the caller guarantees `out_root_entity` is valid storage
                // for one `FfiEntity`; null returned above.
                unsafe { *out_root_entity = FfiEntity::from(root) };
                let uuid_bytes = load_result.node_id.as_bytes();
                // SAFETY: the caller guarantees `out_node_id` points to a 16-byte
                // buffer; null returned above.
                unsafe { std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_node_id, 16) };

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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_load_async(path_ptr: *const u8, path_len: i32) -> u64 {
    if path_ptr.is_null() || path_len < 0 {
        set_last_error("invalid path pointer or length");
        return 0;
    }

    // SAFETY: the caller guarantees `path_ptr` points to `path_len` bytes; null
    // and negative lengths returned above.
    let path_slice = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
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

    let handle = acacia_scripting_core::handle_ids::alloc_handle();
    node_load_ops().insert(handle, op);
    handle
}

/// Unload a loaded node by its 16-byte UUID.
///
/// # Safety
///
/// `node_id_ptr` must point to 16 valid bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_unload(node_id_ptr: *const u8) -> StatusCode {
    if node_id_ptr.is_null() {
        set_last_error("null node_id pointer");
        return StatusCode::InvalidArgument;
    }

    // SAFETY: the caller guarantees `node_id_ptr` points to 16 bytes; null
    // returned above.
    let bytes = unsafe { std::slice::from_raw_parts(node_id_ptr, 16) };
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_get_loaded_ids(out_buf: *mut u8, buf_capacity: i32) -> i32 {
    if out_buf.is_null() || buf_capacity < 0 {
        return -1;
    }

    with_world_mut(|world| {
        let manager = world.resource::<acacia_node::LoadedNodeRegistry>();
        let nodes = manager.loaded_nodes();
        let max_ids = buf_capacity as usize / 16;
        let mut written = 0;

        for node in nodes.values() {
            if written >= max_ids {
                break;
            }
            let uuid_bytes = node.node_id.as_bytes();
            let offset = written * 16;
            // SAFETY: the caller guarantees `out_buf` holds `buf_capacity` bytes,
            // and `written < buf_capacity / 16` keeps `offset + 16` within it.
            unsafe { std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_buf.add(offset), 16) };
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_load_get_node_id(handle: u64, out: *mut u8) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match node_load_ops().get(&handle) {
        Some(op) => match op.node_id() {
            Some(id) => {
                let bytes = id.as_bytes();
                // SAFETY: the caller guarantees `out` points to a 16-byte buffer;
                // null returned above.
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, 16) };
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_load_get_root(
    node_id_ptr: *const u8,
    out_root_entity: *mut FfiEntity,
) -> StatusCode {
    if node_id_ptr.is_null() || out_root_entity.is_null() {
        set_last_error("null node_id or out_root_entity pointer");
        return StatusCode::InvalidArgument;
    }

    // SAFETY: the caller guarantees `node_id_ptr` points to 16 bytes; null
    // returned above.
    let bytes = unsafe { std::slice::from_raw_parts(node_id_ptr, 16) };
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
        // SAFETY: the caller guarantees `out_root_entity` is valid storage for
        // one `FfiEntity`; null returned above.
        unsafe { *out_root_entity = FfiEntity::from(root) };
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_progress(handle: u64) -> f32 {
    node_load_ops()
        .get(&handle)
        .map(|op| op.progress())
        .unwrap_or(0.0)
}

/// Check if a node load operation is ready for activation.
/// Returns 1 if ready, 0 if not.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_is_ready(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_ready() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Check if a node load operation is complete.
/// Returns 1 if complete, 0 if not.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_is_complete(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_complete() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Allow activation of a ready node load operation, queuing the node swap.
/// Returns `StatusCode::Ok` if successfully queued, error otherwise.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_dispose(handle: u64) -> StatusCode {
    match node_load_ops().remove(&handle) {
        Some(_) => StatusCode::Ok,
        None => {
            set_last_error("invalid node load operation handle");
            StatusCode::InvalidArgument
        }
    }
}
