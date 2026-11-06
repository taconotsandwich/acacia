use acacia_core::AssetId;
use acacia_ecs::World;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::AssetOpError;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};

/// A catalog read that found no such asset id.
const FFI_CATALOG_NOT_FOUND: i32 = -1;
/// A call that could not be carried out at all.
pub(super) const FFI_ERROR_I32: i32 = i32::MIN;

/// Why a C asset entry point could not answer.
///
/// Either the operation itself refused, or there is no world installed on this
/// thread to run it against. The second is the FFI's own failure: the
/// thread-local world pointer belongs to the managed dispatch window, and the
/// operations in `acacia_scripting_core::assets` neither read it nor know it
/// exists.
pub(super) enum AssetCallError {
    NoWorld,
    Op(AssetOpError),
}

impl From<AssetOpError> for AssetCallError {
    fn from(error: AssetOpError) -> Self {
        AssetCallError::Op(error)
    }
}

/// Record a failure in the buffer managed code reads it back from.
fn record_asset_error(error: &AssetCallError) {
    match error {
        AssetCallError::NoWorld => set_last_error("no world pointer set"),
        AssetCallError::Op(error) => set_last_error(&error.to_string()),
    }
}

/// The status code a failed asset entry point answers with.
pub(super) fn asset_status(error: AssetCallError) -> StatusCode {
    record_asset_error(&error);
    match error {
        AssetCallError::NoWorld => StatusCode::InternalError,
        AssetCallError::Op(
            AssetOpError::NoAssetServer | AssetOpError::HandleReleased | AssetOpError::Load(_),
        ) => StatusCode::InternalError,
        AssetCallError::Op(_) => StatusCode::InvalidArgument,
    }
}

/// The `i32` sentinel a failed asset entry point answers with.
///
/// A catalog read tells "no such asset id" (-1) apart from "the call itself
/// failed" (`i32::MIN`); an entry point with a single failure sentinel passes
/// that same value as `failure` and gets it back either way.
pub(super) fn asset_sentinel(error: AssetCallError, failure: i32) -> i32 {
    record_asset_error(&error);
    match error {
        AssetCallError::Op(AssetOpError::AssetIdNotFound(_)) => FFI_CATALOG_NOT_FOUND,
        _ => failure,
    }
}

/// Record a failure whose entry point answers with a sentinel of its own type.
pub(super) fn asset_failed(error: AssetCallError) {
    record_asset_error(&error);
}

/// Run an asset operation against the world the managed host installed.
pub(super) fn asset_op<T>(
    op: impl FnOnce(&World) -> Result<T, AssetOpError>,
) -> Result<T, AssetCallError> {
    match read_world(op) {
        Some(result) => result.map_err(AssetCallError::Op),
        None => Err(AssetCallError::NoWorld),
    }
}

/// Run an asset operation that changes the server itself.
pub(super) fn asset_op_mut<T>(
    op: impl FnOnce(&mut World) -> Result<T, AssetOpError>,
) -> Result<T, AssetCallError> {
    match write_world(op) {
        Some(result) => result.map_err(AssetCallError::Op),
        None => Err(AssetCallError::NoWorld),
    }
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

/// Decode a UTF-8 string argument that must not be blank.
///
/// # Safety
///
/// When `len` is positive, `ptr` must point to `len` readable bytes.
pub(super) unsafe fn required_str<'a>(ptr: *const u8, len: i32, subject: &str) -> Option<&'a str> {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        set_last_error(&format!("{subject} is not valid UTF-8"));
        return None;
    };
    if text.trim().is_empty() {
        set_last_error(&format!("{subject} cannot be empty"));
        return None;
    }
    Some(text)
}

mod catalog;
pub use catalog::{
    acacia_asset_add_catalog, acacia_asset_dependency_count_ref, acacia_asset_dependency_ref,
    acacia_asset_dependent_count_ref, acacia_asset_dependent_ref, acacia_asset_path_ref,
    acacia_asset_resident_count, acacia_asset_resolve_key, acacia_asset_type_compatible_ref,
    acacia_asset_type_name_ref, acacia_asset_unload_label,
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

mod loading;
pub use loading::{acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref};

mod group;
pub use group::{
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload, acacia_group_dispose,
    acacia_group_error_count, acacia_group_error_id, acacia_group_error_message,
    acacia_group_failed_count, acacia_group_has_failed, acacia_group_is_complete,
    acacia_group_loaded_count, acacia_group_total_count,
};

mod handle_ops;
pub use handle_ops::{
    acacia_handle_add_ref, acacia_handle_error, acacia_handle_progress, acacia_handle_release,
    acacia_handle_state,
};

mod loaded;
pub use loaded::*;

#[cfg(test)]
#[path = "../tests/ffi/asset/mod.rs"]
mod tests;
