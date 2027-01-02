use acacia_core::{AssetId, NodePose2D, NodePose3D, Quaternion, Vector2, Vector3};
use acacia_loader::AssetServer;
use acacia_loader::handle::UntypedHandle;

use acacia_ffi_abi::{ArgError, IdIn, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    CommandStatusScope, DeferredWorldScope, flush_core_commands, is_deferred,
};
use acacia_scripting_core::spawn::{SpawnOptions, SpawnPlacement};
use acacia_scripting_core::{FfiEntity, FfiNodeSpawnOptions, StatusCode, report};

use crate::script_spawn::{enqueue_node_asset, loaded_node_asset};
/// Load a node asset by stable asset id. Returns a non-zero node asset handle
/// on success, or 0 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_load_ref(asset_id_ptr: IdIn<'_>) -> u64 {
    acacia_ffi_abi::guard(|| {
        let bytes = match required(asset_id_ptr) {
            Ok(bytes) => bytes,
            Err(err) => {
                report("asset_id_ptr", err);
                return 0;
            }
        };
        let id = AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes));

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
    })
}

/// Unload a node asset handle previously returned by `acacia_node_asset_load_ref`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_unload(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            set_last_error("invalid node asset handle");
            return StatusCode::InvalidArgument;
        }

        match acacia_scripting_core::assets::release_asset_handle(handle) {
            Ok(()) => StatusCode::Ok,
            Err(error) => crate::ffi::asset::asset_status(error.into()),
        }
    })
}

/// Get the single reusable-node-asset root dimension.
///
/// Writes the native `NodeDimension` wire code to `out_dimension`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_root_dimension(handle: u64, out_dimension: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_dimension.is_null() {
            return report("out_dimension", ArgError::Null { len: None });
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

        out_dimension.write(acacia_node::engine::node_dimension_as_u8(dimension));
        StatusCode::Ok
    })
}

/// Spawn a loaded asset now, or reserve its identity until the current callback flushes.
///
/// A reserved root is pending until that flush: writes to it queue behind the
/// spawn, reads see it unspawned, and `acacia_node_get_id` and
/// `acacia_node_clone` (as source or parent) return `NotReady`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_node_asset_instantiate(handle: u64, options: FfiNodeSpawnOptions) -> FfiEntity {
    acacia_ffi_abi::guard(|| {
        let placement = match options.placement {
            0 => None,
            1 => Some(SpawnPlacement::D2(NodePose2D::new(
                Vector2::new(options.pose_2d.position.x, options.pose_2d.position.y),
                options.pose_2d.rotation,
                Vector2::new(options.pose_2d.scale.x, options.pose_2d.scale.y),
            ))),
            2 => Some(SpawnPlacement::D3(NodePose3D::new(
                Vector3::new(
                    options.pose_3d.position.x,
                    options.pose_3d.position.y,
                    options.pose_3d.position.z,
                ),
                Quaternion::new(
                    options.pose_3d.rotation.x,
                    options.pose_3d.rotation.y,
                    options.pose_3d.rotation.z,
                    options.pose_3d.rotation.w,
                ),
                Vector3::new(
                    options.pose_3d.scale.x,
                    options.pose_3d.scale.y,
                    options.pose_3d.scale.z,
                ),
            ))),
            _ => {
                set_last_error("invalid node spawn placement");
                return FfiEntity(0);
            }
        };
        let parent = (options.parent.0 != 0).then(|| options.parent.into());
        let keep_world_pose = options.keep_world_pose != 0;
        let mut options = SpawnOptions::default().with_keep_world_pose(keep_world_pose);
        options.parent = parent;
        options.placement = placement;
        let result = if is_deferred() {
            acacia_scripting_core::ffi::access::read_world(|world| enqueue_node_asset(world, handle, options))
        } else {
            with_world_mut(|world| {
                let mut scope = DeferredWorldScope::enter(world);
                let root = enqueue_node_asset(scope.world(), handle, options)?;
                scope.commit();
                let status = CommandStatusScope::capture(|| flush_core_commands(world));
                if status == StatusCode::Ok {
                    Ok(root)
                } else {
                    Err(status)
                }
            })
        };
        match result {
            Some(Ok(root)) => root.into(),
            Some(Err(_)) => FfiEntity(0),
            None => {
                set_last_error("no world pointer set");
                FfiEntity(0)
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/ffi/node_asset/mod.rs"]
mod tests;
