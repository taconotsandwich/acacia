use crate::package_hooks::data_assets;

use acacia_core::AssetId;
use acacia_scripting_core::abi::{IdIn, required, slice, utf8};
use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::{DataAssetEntry, DataAssetStore};
use acacia_scripting_core::error_buffer::{peek_last_error, set_last_error};
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

/// Load a baked `.acaciadata` payload through the C# DataBridge.
///
/// # Safety
///
/// `asset_id_ptr` points to `asset_id_len` readable UTF-8 bytes and
/// `payload_ptr` to `payload_len` readable bytes holding one binary `AVAL`
/// value; either length may be 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `asset_id_ptr` as `asset_id_len` readable UTF-8 bytes.
        let asset_id = match unsafe { utf8(asset_id_ptr, asset_id_len) } {
            Ok(asset_id) => asset_id,
            Err(err) => return report("asset_id_ptr", err),
        };
        // SAFETY: C# passes `payload_ptr` as `payload_len` readable payload bytes.
        let payload = match unsafe { slice(payload_ptr, payload_len) } {
            Ok(payload) => payload,
            Err(err) => return report("payload_ptr", err),
        };
        load_payload(asset_id, payload)
    })
}

/// Load a .acaciadata file by stable asset ID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_data_load_ref(asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let bytes = match required(asset_id_ptr) {
            Ok(bytes) => bytes,
            Err(err) => return report("asset_id_ptr", err),
        };
        load_by_id(AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)))
    })
}

/// Fetch a catalog `.acaciadata` payload and load it under the id's UUID text.
pub(super) fn load_by_id(asset_id: AssetId) -> StatusCode {
    let id_string = asset_id.uuid().to_string();
    let payload =
        match read_resource_optional::<acacia_loader::AssetServer, _>(|server| server.fetch_raw_bytes(asset_id)) {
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
    load_payload(&id_string, &payload)
}

/// Hand one baked payload to the managed DataBridge and record it in the
/// native store.
pub(super) fn load_payload(asset_id: &str, payload: &[u8]) -> StatusCode {
    let type_name = match super::extract_type_name(payload) {
        Ok(name) => name,
        Err(error) => {
            set_last_error(&error.to_string());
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

        let prepared_packages = match data_assets::prepare(world, asset_id, &type_name, payload) {
            Ok(prepared) => prepared,
            Err(error) => {
                set_last_error(&error.to_string());
                return StatusCode::InternalError;
            }
        };

        if let Err(status) = call_managed("load", || {
            // SAFETY: `load_fn` is the managed DataBridge load callback; it reads
            // `asset_id.len()` bytes from `asset_id` and `payload.len()` bytes from
            // `payload`, which both stay borrowed for the call.
            unsafe {
                load_fn(
                    asset_id.as_ptr(),
                    asset_id.len() as i32,
                    0,
                    payload.as_ptr(),
                    payload.len() as i32,
                )
            }
        }) {
            return status;
        }

        data_assets::apply(world, prepared_packages);

        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        let store = world.resource_mut::<DataAssetStore>();
        store.insert(DataAssetEntry {
            asset_id: asset_id.to_owned(),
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

/// Run one managed DataBridge load or reload callback. A failed call keeps the
/// error the callback sent through [`acacia_data_report_load_error`], such as a
/// tree error with its field path, as the last error, or names `operation` when
/// the callback sent none.
fn call_managed(operation: &str, call: impl FnOnce() -> i32) -> Result<(), StatusCode> {
    set_last_error("");
    if call() == 0 {
        return Ok(());
    }
    if peek_last_error().is_empty() {
        set_last_error(&format!("managed data {operation} failed"));
    }
    Err(StatusCode::InternalError)
}

/// Record why the managed DataBridge failed the load or reload it is running,
/// as the last error its native caller reports.
///
/// # Safety
///
/// `message_ptr` points to `message_len` readable UTF-8 bytes, or
/// `message_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_report_load_error(message_ptr: *const u8, message_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `message_ptr` as `message_len` readable UTF-8 bytes.
        match unsafe { utf8(message_ptr, message_len) } {
            Ok(message) => {
                set_last_error(message);
                StatusCode::Ok
            }
            Err(err) => report("message_ptr", err),
        }
    })
}

/// Evict a data asset from both Rust and C# caches.
///
/// # Safety
///
/// `asset_id_ptr` points to `asset_id_len` readable UTF-8 bytes, or
/// `asset_id_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `asset_id_ptr` as `asset_id_len` readable UTF-8 bytes.
        let asset_id = match unsafe { utf8(asset_id_ptr, asset_id_len) } {
            Ok(asset_id) => asset_id,
            Err(err) => return report("asset_id_ptr", err),
        };

        match with_world_mut(|world| {
            let prepared_packages = match data_assets::prepare(world, asset_id, "", &[]) {
                Ok(prepared) => prepared,
                Err(error) => {
                    set_last_error(&error.to_string());
                    return StatusCode::InternalError;
                }
            };
            if let Some(evict_fn) = world.get_resource::<DataDispatcher>().and_then(|d| d.evict)
            // SAFETY: `evict_fn` is the managed DataBridge evict export the host installed
            // in `DataDispatcher` at init, with the `DataEvictFn` signature. It reads
            // `asset_id.len()` bytes from `asset_id`, a `&str` borrowed from the caller's
            // buffer for this whole call; that length came from the non-negative i32
            // `asset_id_len`, so the cast back to i32 is lossless.
            && unsafe { evict_fn(asset_id.as_ptr(), asset_id.len() as i32) } != 0
            {
                set_last_error("managed data eviction failed");
                return StatusCode::InternalError;
            }

            if world.get_resource::<DataAssetStore>().is_none() {
                world.insert_resource(DataAssetStore::new());
            }
            data_assets::apply(world, prepared_packages);
            let store = world.resource_mut::<DataAssetStore>();
            store.remove(asset_id);

            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Hot-reload a data asset from a newly baked binary payload.
///
/// # Safety
///
/// `asset_id_ptr` points to `asset_id_len` readable UTF-8 bytes and
/// `payload_ptr` to `payload_len` readable bytes holding one binary `AVAL`
/// value; either length may be 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `asset_id_ptr` as `asset_id_len` readable UTF-8 bytes.
        let asset_id = match unsafe { utf8(asset_id_ptr, asset_id_len) } {
            Ok(asset_id) => asset_id,
            Err(err) => return report("asset_id_ptr", err),
        };
        // SAFETY: C# passes `payload_ptr` as `payload_len` readable payload bytes.
        let payload = match unsafe { slice(payload_ptr, payload_len) } {
            Ok(payload) => payload,
            Err(err) => return report("payload_ptr", err),
        };
        let type_name = match super::extract_type_name(payload) {
            Ok(name) => name,
            Err(error) => {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
        };

        match with_world_mut(|world| {
            let reload_fn = match world.get_resource::<DataDispatcher>().and_then(|d| d.reload) {
                Some(f) => f,
                None => {
                    set_last_error("data dispatcher not initialized");
                    return StatusCode::InternalError;
                }
            };

            let prepared_packages = match data_assets::prepare(world, asset_id, &type_name, payload) {
                Ok(prepared) => prepared,
                Err(error) => {
                    set_last_error(&error.to_string());
                    return StatusCode::InternalError;
                }
            };

            if let Err(status) = call_managed("reload", || {
                // SAFETY: `reload_fn` is the managed DataBridge reload callback; it reads
                // `asset_id.len()` bytes from `asset_id` and `payload.len()` bytes from
                // `payload`, which both stay borrowed for the call.
                unsafe {
                    reload_fn(
                        asset_id.as_ptr(),
                        asset_id.len() as i32,
                        payload.as_ptr(),
                        payload.len() as i32,
                    )
                }
            }) {
                return status;
            }

            data_assets::apply(world, prepared_packages);

            if let Some(store) = world.get_resource_mut::<DataAssetStore>()
                && let Some(entry) = store.by_id.get_mut(asset_id)
            {
                entry.type_name = type_name;
                entry.payload = payload.to_vec();
            }

            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
