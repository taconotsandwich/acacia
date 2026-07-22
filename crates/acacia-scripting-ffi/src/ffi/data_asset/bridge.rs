#[cfg(feature = "acacia-input")]
use acacia_input::InputResource;

use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::{DataAssetEntry, DataAssetStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world_read;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

#[cfg(feature = "acacia-input")]
const INPUT_ACTION_MAP_ASSET_TYPE: &str = "InputActionMapAsset";

/// Load a baked `.acaciadata` payload through the C# DataBridge.
///
/// # Safety
///
/// Each pointer must be valid for reads of its paired length. `asset_id` must be
/// valid UTF-8; `payload_ptr` must contain one binary `AVAL` value.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 || payload_ptr.is_null() || payload_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let payload = std::slice::from_raw_parts(payload_ptr, payload_len as usize);
    let type_name = match super::extract_type_name(payload) {
        Ok(name) => name,
        Err(error) => {
            set_last_error(&error);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let load_fn = match world.get_resource::<DataDispatcher>().and_then(|d| d.load) {
            Some(f) => f,
            None => {
                set_last_error("data dispatcher not initialized");
                return StatusCode::InternalError;
            }
        };

        let result = unsafe {
            load_fn(
                asset_id.as_ptr(),
                asset_id.len() as i32,
                0,
                payload.as_ptr(),
                payload.len() as i32,
            )
        };

        if result != 0 {
            set_last_error("managed data load failed");
            return StatusCode::InternalError;
        }

        #[cfg(feature = "acacia-input")]
        {
            if type_name == INPUT_ACTION_MAP_ASSET_TYPE {
                let config = match super::input_config_from_binary(payload) {
                    Ok(config) => config,
                    Err(error) => {
                        set_last_error(&error);
                        return StatusCode::InternalError;
                    }
                };
                if world.get_resource::<InputResource>().is_none() {
                    world.insert_resource(InputResource::new());
                }
                let input = world.resource_mut::<InputResource>();
                match config.build(&mut input.interner) {
                    Ok((map_set, _acc, _cap)) => {
                        input.merge_maps(map_set);
                    }
                    Err(e) => {
                        set_last_error(&format!("input config build failed: {e}"));
                        return StatusCode::InternalError;
                    }
                }
            }
        }

        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        let store = world.resource_mut::<DataAssetStore>();
        store.insert(DataAssetEntry {
            asset_id,
            type_name,
            type_id: 0,
            payload: payload.to_vec(),
        });

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load a .acaciadata file by stable asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_load_ref(asset_id_ptr: *const u8) -> StatusCode {
    if asset_id_ptr.is_null() {
        set_last_error("null data asset id pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let uuid = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    let id_string = uuid.to_string();
    let asset_id = acacia_core::AssetId::from_uuid(uuid);

    let payload = match with_world_read(|world| {
        world
            .get_resource::<acacia_loader::AssetServer>()
            .map(|server| server.fetch_raw_bytes(asset_id))
    }) {
        Some(Some(Ok(bytes))) => bytes,
        Some(Some(Err(err))) => {
            set_last_error(&format!("data asset fetch failed for {id_string}: {err}"));
            return StatusCode::InternalError;
        }
        _ => {
            set_last_error(&format!(
                "data asset is not present in the runtime catalog: {id_string}"
            ));
            return StatusCode::InternalError;
        }
    };

    unsafe {
        acacia_data_load(
            id_string.as_ptr(),
            id_string.len() as i32,
            payload.as_ptr(),
            payload.len() as i32,
        )
    }
}

/// Evict a data asset from both Rust and C# caches.
///
/// # Safety
///
/// `asset_id_ptr` must point to valid UTF-8 bytes of length `asset_id_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_evict(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if let Some(evict_fn) = world.get_resource::<DataDispatcher>().and_then(|d| d.evict) {
            unsafe {
                evict_fn(asset_id.as_ptr(), asset_id.len() as i32);
            }
        }

        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        let store = world.resource_mut::<DataAssetStore>();
        store.remove(&asset_id);

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Hot-reload a data asset from a newly baked binary payload.
///
/// # Safety
///
/// `asset_id_ptr` must be valid UTF-8 and `payload_ptr` must contain one binary
/// `AVAL` value.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 || payload_ptr.is_null() || payload_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let payload = std::slice::from_raw_parts(payload_ptr, payload_len as usize);
    let type_name = match super::extract_type_name(payload) {
        Ok(name) => name,
        Err(error) => {
            set_last_error(&error);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reload_fn = match world
            .get_resource::<DataDispatcher>()
            .and_then(|d| d.reload)
        {
            Some(f) => f,
            None => {
                set_last_error("data dispatcher not initialized");
                return StatusCode::InternalError;
            }
        };

        let result = unsafe {
            reload_fn(
                asset_id.as_ptr(),
                asset_id.len() as i32,
                payload.as_ptr(),
                payload.len() as i32,
            )
        };

        if result != 0 {
            set_last_error("managed data reload failed");
            return StatusCode::InternalError;
        }

        #[cfg(feature = "acacia-input")]
        {
            if type_name == INPUT_ACTION_MAP_ASSET_TYPE {
                let config = match super::input_config_from_binary(payload) {
                    Ok(config) => config,
                    Err(error) => {
                        set_last_error(&error);
                        return StatusCode::InternalError;
                    }
                };
                if world.get_resource::<InputResource>().is_none() {
                    world.insert_resource(InputResource::new());
                }
                let input = world.resource_mut::<InputResource>();
                match config.build(&mut input.interner) {
                    Ok((map_set, _acc, _cap)) => {
                        input.merge_maps(map_set);
                    }
                    Err(e) => {
                        set_last_error(&format!("input config build failed: {e}"));
                        return StatusCode::InternalError;
                    }
                }
            }
        }

        if let Some(store) = world.get_resource_mut::<DataAssetStore>() {
            if let Some(entry) = store.by_id.get_mut(&asset_id) {
                entry.type_name = type_name;
                entry.payload = payload.to_vec();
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
