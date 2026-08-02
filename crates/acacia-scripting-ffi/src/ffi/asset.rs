use acacia_core::AssetId;

use acacia_scripting_core::error_buffer::set_last_error;

// The handle table these entry points resolve against lives in
// acacia-scripting-core, so that FFI domains hosted in the crates that define
// their assets can reach it without depending on this one. Re-exported under
// the names the domains here already use.
#[cfg(any(
    feature = "acacia-video",
    all(
        feature = "acacia-audio",
        any(feature = "dimension-2d", feature = "dimension-3d")
    )
))]
pub(crate) use acacia_scripting_core::ffi::asset_registry::typed_asset_handle;
pub(crate) use acacia_scripting_core::ffi::asset_registry::{
    alloc_asset_handle, asset_handles, loaded_asset, release_asset_handle,
};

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
