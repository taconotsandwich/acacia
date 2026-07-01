use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use acacia_core::AssetId;
use acacia_loader::handle::{HandleState, UntypedHandle};
use acacia_loader::AssetServer;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

pub(crate) struct FfiAssetHandle {
    handle: UntypedHandle,
    refs: AtomicU32,
}

impl FfiAssetHandle {
    pub(crate) fn new(handle: UntypedHandle) -> Self {
        handle.add_ref();
        Self {
            handle,
            refs: AtomicU32::new(1),
        }
    }

    pub(crate) fn handle(&self) -> &UntypedHandle {
        &self.handle
    }

    fn error_message(&self) -> Option<String> {
        self.handle.error().map(|error| error.to_string())
    }

    pub(crate) fn add_ref(&self) -> bool {
        if self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                if count == 0 {
                    None
                } else {
                    count.checked_add(1)
                }
            })
            .is_ok()
        {
            self.handle.add_ref();
            true
        } else {
            false
        }
    }

    pub(crate) fn release_ref(&self) -> Option<u32> {
        let previous = self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_sub(1)
            })
            .ok()?;
        self.handle.remove_ref();
        Some(previous - 1)
    }
}

static ASSET_HANDLES: OnceLock<DashMap<u64, Arc<FfiAssetHandle>>> = OnceLock::new();

pub(crate) fn asset_handles() -> &'static DashMap<u64, Arc<FfiAssetHandle>> {
    ASSET_HANDLES.get_or_init(DashMap::new)
}

pub(crate) fn alloc_asset_handle(handle: UntypedHandle) -> u64 {
    let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
    asset_handles().insert(ffi_handle, Arc::new(FfiAssetHandle::new(handle)));
    ffi_handle
}

pub(crate) fn release_asset_handle(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    let remaining = match entry.release_ref() {
        Some(count) => count,
        None => {
            set_last_error("invalid asset handle");
            return StatusCode::InvalidArgument;
        }
    };
    drop(entry);

    if remaining == 0 {
        asset_handles().remove(&handle);
    }
    StatusCode::Ok
}

pub(super) unsafe fn copy_utf8(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

pub(crate) fn loaded_asset<T: acacia_core::Asset>(handle: u64) -> Option<Arc<T>> {
    let asset = asset_handles().get(&handle)?;
    let typed = asset.handle().typed::<T>()?;
    typed.get()
}

#[cfg(feature = "acacia-audio")]
pub(crate) fn typed_asset_handle<T: acacia_core::Asset>(
    handle: u64,
) -> Option<acacia_loader::Handle<T>> {
    let asset = asset_handles().get(&handle)?;
    asset.handle().typed::<T>()
}

mod catalog;
#[cfg(test)]
use catalog::catalog_type_matches_request;
pub use catalog::{
    acacia_asset_add_catalog, acacia_asset_dependency_count_ref, acacia_asset_dependency_ref,
    acacia_asset_dependent_count_ref, acacia_asset_dependent_ref, acacia_asset_path_ref,
    acacia_asset_resident_count, acacia_asset_type_compatible_ref, acacia_asset_type_name_ref,
    acacia_asset_unload_label,
};

pub(super) unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return None;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let uuid = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    if uuid.is_nil() {
        set_last_error("asset id cannot be empty");
        return None;
    }

    Some(AssetId::from_uuid(uuid))
}

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`.
/// `key_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load(
    key_ptr: *const u8,
    key_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if key_ptr.is_null() || key_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let key_slice = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
    let key_str = match std::str::from_utf8(key_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("key is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if key_str.trim().is_empty() {
        set_last_error("key cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_key_untyped(key_str) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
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

/// Load an asset by stable asset ID. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_ref(
    asset_id_ptr: *const u8,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_id_untyped(id) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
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

/// Reload an already tracked asset from raw bytes using its registered loader.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `data_ptr` must point to `data_len` readable bytes when `data_len` is positive.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_reload_ref(
    asset_id_ptr: *const u8,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if data_len < 0 || (data_ptr.is_null() && data_len > 0) {
        set_last_error("invalid reload data");
        return StatusCode::InvalidArgument;
    }
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };
    let data = if data_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.perform_reload(id, data) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&format!("{err}"));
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

mod group;
use group::group_handles;
pub use group::{
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload, acacia_group_dispose,
    acacia_group_error_count, acacia_group_error_id, acacia_group_error_message,
    acacia_group_failed_count, acacia_group_has_failed, acacia_group_is_complete,
    acacia_group_loaded_count, acacia_group_total_count,
};

/// Get the loading state of an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_state(handle: u64) -> u8 {
    match asset_handles().get(&handle) {
        Some(h) => h.handle().state() as u8,
        None => {
            set_last_error("invalid asset handle");
            u8::MAX
        }
    }
}

/// Get the loading progress of an asset or group handle (0.0 to 1.0).
#[no_mangle]
pub extern "C" fn acacia_handle_progress(handle: u64) -> f32 {
    if let Some(asset) = asset_handles().get(&handle) {
        return if asset.handle().state() == HandleState::Loaded {
            1.0
        } else {
            0.0
        };
    }

    group_handles()
        .get(&handle)
        .map(|g| g.progress())
        .unwrap_or_else(|| {
            set_last_error("invalid asset or group handle");
            -1.0
        })
}

/// Get the loading error message for an asset handle.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns 0 when the handle has no error and
/// -1 when the handle is invalid.
#[no_mangle]
pub unsafe extern "C" fn acacia_handle_error(handle: u64, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let Some(asset) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return -1;
    };

    let Some(message) = asset.error_message() else {
        return 0;
    };
    let bytes = message.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

mod loaded;
pub use loaded::*;

/// Release an asset handle, decrementing its reference count.
#[no_mangle]
pub extern "C" fn acacia_handle_release(handle: u64) -> StatusCode {
    release_asset_handle(handle)
}

/// Add a reference to an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_add_ref(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    if !entry.add_ref() {
        set_last_error("asset handle is released or reference count overflowed");
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}

#[cfg(test)]
#[path = "asset/tests.rs"]
mod tests;
