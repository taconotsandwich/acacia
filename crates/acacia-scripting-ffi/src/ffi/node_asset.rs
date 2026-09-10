use acacia_core::AssetId;
use acacia_loader::handle::UntypedHandle;
use acacia_loader::{AssetServer, HandleState};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiTransform3D, StatusCode};

fn loaded_node_asset(handle: u64) -> Result<(AssetId, acacia_node::NodeFile), String> {
    let Some(asset) = acacia_scripting_core::assets::asset_handles().get(&handle) else {
        return Err("invalid node asset handle".to_string());
    };
    let Some(typed) = asset.handle().typed::<acacia_node::NodeAsset>() else {
        return Err("handle is not a NodeAsset".to_string());
    };
    match typed.state() {
        HandleState::Loaded => {}
        HandleState::Failed => {
            return Err(typed
                .error()
                .map(|error| error.to_string())
                .unwrap_or_else(|| "node asset load failed".to_string()));
        }
        state => {
            return Err(format!("node asset is not loaded: {state:?}"));
        }
    }
    typed
        .get()
        .map(|tree_asset| (typed.id(), tree_asset.0.clone()))
        .ok_or_else(|| "node asset data is missing".to_string())
}

/// Load a node asset by stable asset id. Returns a non-zero node asset handle
/// on success, or 0 on error.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_asset_load_ref(asset_id_ptr: *const u8) -> u64 {
    if asset_id_ptr.is_null() {
        set_last_error("null node asset id pointer");
        return 0;
    }

    let bytes = std::slice::from_raw_parts(asset_id_ptr, 16);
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
#[no_mangle]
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
#[no_mangle]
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
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidHandle;
        }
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

/// Instantiate a loaded node asset.
///
/// When `has_transform` is non-zero, `transform` places the root as a 3D-root
/// placement override (`root_transform` / `WorldPose`). When it is zero no root
/// placement is requested and the asset spawns at its authored transforms; this
/// is the only path under which a general- or 2D-rooted asset can instantiate,
/// since root placement is rejected for those kinds.
///
/// Returns the root entity of the instantiated node asset, or a null entity
/// (bits == 0) on failure.
#[no_mangle]
pub extern "C" fn acacia_node_asset_instantiate(
    handle: u64,
    _transform: FfiTransform3D,
    has_transform: u8,
) -> FfiEntity {
    let (asset_id, tree_file) = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(err) => {
            set_last_error(&err);
            return FfiEntity(0);
        }
    };

    let root_placement = if has_transform == 0 {
        None
    } else {
        #[cfg(feature = "dimension-3d")]
        {
            Some(acacia_node::NodeRootPlacement::D3(_transform.into()))
        }
        #[cfg(not(feature = "dimension-3d"))]
        {
            set_last_error("3D root placement requires the 3D engine package");
            return FfiEntity(0);
        }
    };

    match with_world_mut(|world| {
        let registry = match world.remove_resource::<acacia_node::NodeComponentRegistry>() {
            Some(r) => r,
            None => {
                set_last_error("NodeComponentRegistry not found");
                return FfiEntity(0);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_node::instantiate_node_file_with_sources(
                world,
                &registry,
                &tree_file,
                acacia_node::NodeInstantiationOptions {
                    asset_id: Some(asset_id),
                    root_placement,
                    ..Default::default()
                },
            )
            .map(|instance| instance.load)
        }));
        world.insert_resource(registry);
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                set_last_error("node asset instantiation panicked");
                return FfiEntity(0);
            }
        };
        match result {
            Ok(load_result) => {
                if let Some(&root) = load_result.root_entities.first() {
                    acacia_node::mark_node_entities(world, &load_result.all_entities);
                    root.into()
                } else {
                    set_last_error("node asset has no root entities");
                    FfiEntity(0)
                }
            }
            Err(e) => {
                set_last_error(&format!("node asset instantiation failed: {e}"));
                FfiEntity(0)
            }
        }
    }) {
        Some(entity) => entity,
        None => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/node_asset/mod.rs"]
mod tests;
