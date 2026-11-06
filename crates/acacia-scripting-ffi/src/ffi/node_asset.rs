use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_loader::handle::UntypedHandle;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    DeferredWorldScope, flush_core_commands, is_deferred,
};
use acacia_scripting_core::spawn::{SpawnOptions, SpawnPlacement};
use acacia_scripting_core::{FfiEntity, FfiNodeSpawnOptions, StatusCode};

use acacia_node::script_spawn::{enqueue_node_asset, loaded_node_asset};
/// Load a node asset by stable asset id. Returns a non-zero node asset handle
/// on success, or 0 on error.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_asset_load_ref(asset_id_ptr: *const u8) -> u64 {
    if asset_id_ptr.is_null() {
        set_last_error("null node asset id pointer");
        return 0;
    }

    // SAFETY: the caller guarantees `asset_id_ptr` points to 16 UUID bytes;
    // null returned above.
    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()));

    match read_resource_optional::<AssetServer, _>(|server| {
        let handle = server.load::<acacia_node::NodeAsset>(id);
        let untyped = UntypedHandle::from_typed(&handle);
        acacia_scripting_core::assets::alloc_asset_handle(untyped)
    }) {
        Some(Some(handle)) => handle,
        Some(None) => {
            set_last_error("AssetServer not found");
            0
        }
        None => {
            set_last_error("no world pointer set");
            0
        }
    }
}

/// Unload a node asset handle previously returned by `acacia_node_asset_load_ref`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_unload(handle: u64) -> StatusCode {
    if handle == 0 {
        set_last_error("invalid node asset handle");
        return StatusCode::InvalidArgument;
    }

    match acacia_scripting_core::assets::release_asset_handle(handle) {
        Ok(()) => StatusCode::Ok,
        Err(error) => crate::ffi::asset::asset_status(error.into()),
    }
}

/// Get the single reusable-node-asset root dimension.
///
/// Writes the native `NodeDimension` wire code to `out_dimension`.
///
/// # Safety
///
/// `out_dimension` must be null or point to writable `u8` storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_node_asset_root_dimension(
    handle: u64,
    out_dimension: *mut u8,
) -> StatusCode {
    if out_dimension.is_null() {
        set_last_error("null node asset root dimension output");
        return StatusCode::InvalidArgument;
    }

    let (_, tree_file) = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(status) => return status,
    };

    let dimension = match acacia_node::node_file_root_dimension(&tree_file) {
        Ok(dimension) => dimension,
        Err(err) => {
            set_last_error(&format!("node asset root dimension failed: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    unsafe {
        *out_dimension = dimension.as_u8();
    }
    StatusCode::Ok
}

/// Spawn a loaded asset now, or reserve its identity until the current callback flushes.
///
/// A reserved root is pending until that flush: writes to it queue behind the
/// spawn, reads see it unspawned, and `acacia_node_get_id` and
/// `acacia_node_clone` (as source or parent) return `NotReady`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_instantiate(
    handle: u64,
    options: FfiNodeSpawnOptions,
) -> FfiEntity {
    let placement = match options.placement {
        0 => None,
        1 => Some(SpawnPlacement::D2 {
            position: [options.pose_2d.position.x, options.pose_2d.position.y],
            rotation: options.pose_2d.rotation,
            scale: [options.pose_2d.scale.x, options.pose_2d.scale.y],
        }),
        2 => Some(SpawnPlacement::D3 {
            position: [
                options.pose_3d.position.x,
                options.pose_3d.position.y,
                options.pose_3d.position.z,
            ],
            rotation: [
                options.pose_3d.rotation.x,
                options.pose_3d.rotation.y,
                options.pose_3d.rotation.z,
                options.pose_3d.rotation.w,
            ],
            scale: [
                options.pose_3d.scale.x,
                options.pose_3d.scale.y,
                options.pose_3d.scale.z,
            ],
        }),
        _ => {
            set_last_error("invalid node spawn placement");
            return FfiEntity(0);
        }
    };
    let options = SpawnOptions {
        parent: (options.parent.0 != 0).then(|| options.parent.into()),
        placement,
        keep_world_pose: options.keep_world_pose != 0,
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if is_deferred() {
            acacia_scripting_core::ffi::access::read_world(|world| {
                enqueue_node_asset(world, handle, options)
            })
        } else {
            with_world_mut(|world| {
                let mut scope = DeferredWorldScope::enter(world);
                let root = enqueue_node_asset(scope.world(), handle, options)?;
                scope.commit();
                let status = flush_core_commands(world);
                if status == StatusCode::Ok {
                    Ok(root)
                } else {
                    Err(status)
                }
            })
        }
    }));
    match result {
        Ok(Some(Ok(root))) => root.into(),
        Ok(Some(Err(_))) => FfiEntity(0),
        Ok(None) => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
        Err(_) => {
            set_last_error("node asset spawn panicked");
            FfiEntity(0)
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/node_asset/mod.rs"]
mod tests;
