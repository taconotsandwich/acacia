use acacia_core::AssetId;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_loader::handle::UntypedHandle;
use acacia_loader::{AssetServer, HandleState};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiTransform3D, StatusCode};

fn loaded_node_asset(handle: u64) -> Result<acacia_node::NodeFile, String> {
    let Some(asset) = crate::ffi::asset::asset_handles().get(&handle) else {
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
        .map(|tree_asset| tree_asset.0.clone())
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

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(server) => server,
            None => {
                set_last_error("AssetServer not found");
                return 0;
            }
        };

        let handle = server.load::<acacia_node::NodeAsset>(id);
        let untyped = UntypedHandle::from_typed(&handle);
        crate::ffi::asset::alloc_asset_handle(untyped)
    }) {
        Some(handle) => handle,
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

    crate::ffi::asset::release_asset_handle(handle)
}

/// Instantiate a loaded node asset at the given transform.
///
/// Returns the root entity of the instantiated node asset, or a null entity
/// (bits == 0) on failure.
#[no_mangle]
pub extern "C" fn acacia_node_asset_instantiate(
    handle: u64,
    transform: FfiTransform3D,
) -> FfiEntity {
    let tree_file = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(err) => {
            set_last_error(&err);
            return FfiEntity(0);
        }
    };

    let local_transform: LocalTransform3D = transform.into();

    match with_world_mut(|world| {
        let registry = match world.remove_resource::<acacia_node::NodeComponentRegistry>() {
            Some(r) => r,
            None => {
                set_last_error("NodeComponentRegistry not found");
                return FfiEntity(0);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_node::instantiate_node_file(world, &registry, &tree_file, Some(local_transform))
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
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_loader::AssetServer;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiQuat, FfiVec3};

    fn one_node_toml(asset_id: uuid::Uuid, node_id: uuid::Uuid) -> String {
        format!(
            r#"[node_file]
id = "{asset_id}"
name = "Test Node"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
"#
        )
    }

    #[test]
    fn node_asset_load_ref_null_returns_zero() {
        let handle = unsafe { acacia_node_asset_load_ref(std::ptr::null()) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_asset_load_ref_no_world_returns_zero() {
        let bytes = [0u8; 16];
        let handle = unsafe { acacia_node_asset_load_ref(bytes.as_ptr()) };
        assert_eq!(handle, 0);
    }

    #[test]
    fn node_asset_load_ref_uses_asset_server_handle() {
        clear_world_ptr();
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(acacia_node::NodeAssetLoader);

        let id = AssetId::new();
        let asset_id = uuid::Uuid::new_v4();
        let node_id = uuid::Uuid::new_v4();
        let toml = one_node_toml(asset_id, node_id);
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
        assert_eq!(loaded.state(), HandleState::Loaded);

        world.insert_resource(server);
        assert!(set_world_ptr(&mut world as *mut World));

        let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
        assert_ne!(handle, 0);
        assert_eq!(
            crate::ffi::asset::acacia_handle_state(handle),
            HandleState::Loaded as u8
        );
        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
    }

    #[test]
    fn node_asset_instantiate_uses_loaded_node_asset() {
        clear_world_ptr();
        let mut world = World::new();
        acacia_node::register_node_runtime_components(&mut world);
        world.insert_resource(acacia_node::NodeComponentRegistry::default());

        let mut server = AssetServer::new();
        server.register_loader(acacia_node::NodeAssetLoader);

        let id = AssetId::new();
        let asset_id = uuid::Uuid::new_v4();
        let node_id = uuid::Uuid::new_v4();
        let toml = one_node_toml(asset_id, node_id);
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
        assert_eq!(loaded.state(), HandleState::Loaded);

        world.insert_resource(server);
        assert!(set_world_ptr(&mut world as *mut World));

        let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
        assert_ne!(handle, 0);

        let transform = FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        let entity = acacia_node_asset_instantiate(handle, transform);
        assert_ne!(entity, FfiEntity(0));
        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
    }

    #[test]
    fn node_asset_instantiate_no_world_returns_null_entity() {
        let transform = FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        let entity = acacia_node_asset_instantiate(0, transform);
        assert_eq!(entity, FfiEntity(0), "returns null entity without world");
    }
}
