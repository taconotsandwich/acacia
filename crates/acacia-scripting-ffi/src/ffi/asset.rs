use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use acacia_core::AssetId;
use acacia_loader::handle::UntypedHandle;

use acacia_scripting_core::error_buffer::set_last_error;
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

#[cfg(any(
    feature = "acacia-video",
    all(
        feature = "acacia-audio",
        any(feature = "internal-core2d", feature = "internal-core3d")
    )
))]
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

#[path = "asset/loading.rs"]
mod loading;
pub use loading::{acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref};

mod group;
use group::group_handles;
pub use group::{
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload, acacia_group_dispose,
    acacia_group_error_count, acacia_group_error_id, acacia_group_error_message,
    acacia_group_failed_count, acacia_group_has_failed, acacia_group_is_complete,
    acacia_group_loaded_count, acacia_group_total_count,
};

#[path = "asset/handle_ops.rs"]
mod handle_ops;
pub use handle_ops::{
    acacia_handle_add_ref, acacia_handle_error, acacia_handle_progress, acacia_handle_release,
    acacia_handle_state,
};

mod loaded;
pub use loaded::*;

#[cfg(test)]
#[path = "asset/tests.rs"]
mod tests;
