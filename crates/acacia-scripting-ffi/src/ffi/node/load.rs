use std::sync::OnceLock;

use dashmap::DashMap;

use acacia_node::{LoadedNodeOwner, NodeLoadOperation};
use acacia_scripting_core::abi::{ArgError, IdIn, IdOut, Out, out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::report;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{parse_node_id, require_non_blank};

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
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_load(
    path_ptr: *const u8,
    path_len: i32,
    out_root_entity: Out<'_, FfiEntity>,
    out_node_id: IdOut<'_>,
) -> StatusCode {
    // SAFETY: C# passes `path_ptr` as `path_len` readable bytes.
    let path_str = match unsafe { utf8(path_ptr, path_len) } {
        Ok(path) => path,
        Err(err) => return report("path_ptr", err),
    };
    if out_root_entity.is_null() {
        return report("out_root_entity", ArgError::Null { len: None });
    }
    if out_node_id.is_null() {
        return report("out_node_id", ArgError::Null { len: None });
    }
    let path_str = match require_non_blank(path_str, "path") {
        Ok(path) => path,
        Err(status) => return status,
    };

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

                out_root_entity.write(FfiEntity::from(root));
                out_node_id.write(*load_result.node_id.as_bytes());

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
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_load_async(path_ptr: *const u8, path_len: i32) -> u64 {
    // SAFETY: C# passes `path_ptr` as `path_len` readable bytes.
    let path_str = match unsafe { utf8(path_ptr, path_len) } {
        Ok(path) => path,
        Err(err) => {
            report("path_ptr", err);
            return 0;
        }
    };
    let Ok(path_str) = require_non_blank(path_str, "path") else {
        return 0;
    };

    let op = match with_world_mut(|world| acacia_node::load_node_async(world, path_str)) {
        Some(op) => op,
        None => return 0,
    };

    let handle = acacia_scripting_core::handle_ids::alloc_handle();
    node_load_ops().insert(handle, op);
    handle
}

/// Unload a loaded node by its 16-byte UUID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_unload(node_id_ptr: IdIn<'_>) -> StatusCode {
    let node_id_ptr = match required(node_id_ptr) {
        Ok(bytes) => bytes,
        Err(err) => return report("node_id_ptr", err),
    };
    let node_id = match parse_node_id(node_id_ptr) {
        Ok(node_id) => node_id,
        Err(status) => return status,
    };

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
/// `out_buf` points to `buf_capacity` writable bytes, or `buf_capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_get_loaded_ids(out_buf: *mut u8, buf_capacity: i32) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_capacity` writable bytes.
    let out = match unsafe { out_slice(out_buf, buf_capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return -1;
        }
    };

    with_world_mut(|world| {
        let manager = world.resource::<acacia_node::LoadedNodeRegistry>();
        let mut written = 0;
        for (slot, node) in out
            .as_chunks_mut::<16>()
            .0
            .iter_mut()
            .zip(manager.loaded_nodes().values())
        {
            slot.write_copy_of_slice(node.node_id.as_bytes());
            written += 1;
        }
        written
    })
    .unwrap_or(-1)
}

/// Get the node ID of a node load operation.
/// Writes 16 bytes to `out` if the node ID is available.
/// Returns `StatusCode::Ok` if written, `StatusCode::NotFound` if not yet available.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_get_node_id(handle: u64, out: IdOut<'_>) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }

    match node_load_ops().get(&handle) {
        Some(op) => match op.node_id() {
            Some(id) => {
                out.write(*id.as_bytes());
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_get_root(
    node_id_ptr: IdIn<'_>,
    out_root_entity: Out<'_, FfiEntity>,
) -> StatusCode {
    let node_id_ptr = match required(node_id_ptr) {
        Ok(bytes) => bytes,
        Err(err) => return report("node_id_ptr", err),
    };
    if out_root_entity.is_null() {
        return report("out_root_entity", ArgError::Null { len: None });
    }
    let node_id = match parse_node_id(node_id_ptr) {
        Ok(node_id) => node_id,
        Err(status) => return status,
    };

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
        out_root_entity.write(FfiEntity::from(root));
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_progress(handle: u64) -> f32 {
    node_load_ops()
        .get(&handle)
        .map(|op| op.progress())
        .unwrap_or(0.0)
}

/// Check if a node load operation is ready for activation.
/// Returns 1 if ready, 0 if not.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_is_ready(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_ready() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Check if a node load operation is complete.
/// Returns 1 if complete, 0 if not.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_load_is_complete(handle: u64) -> i32 {
    node_load_ops()
        .get(&handle)
        .map(|op| if op.is_complete() { 1 } else { 0 })
        .unwrap_or(0)
}

/// Allow activation of a ready node load operation, queuing the node swap.
/// Returns `StatusCode::Ok` if successfully queued, error otherwise.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
