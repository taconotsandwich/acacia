use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

use super::bake;
use crate::ffi::data_asset::{
    acacia_data_evict, acacia_data_load, acacia_data_load_ref, acacia_data_register_project_settings,
    acacia_data_register_type, acacia_data_reload,
};

/// A null name with length 0 is the empty name, so registration reaches the
/// world lookup instead of a pointer error.
#[test]
fn register_type_null_empty_name_reads_as_empty() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_data_register_type(1, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn register_type_negative_len() {
    let name = "Test";
    // SAFETY: the export rejects the negative length before reading `name`.
    let status = unsafe { acacia_data_register_type(1, name.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: negative length -1");
}

#[test]
fn load_null_ptr() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_data_load(std::ptr::null(), 0, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

/// A null payload that claims bytes used to be read as a slice; it is now
/// refused by name before any world is consulted.
#[test]
fn load_null_payload_with_a_length_is_refused_by_name() {
    let id = "test-id";
    // SAFETY: `id` is live for `id.len()` bytes; the export rejects the null
    // payload with a nonzero length before reading it.
    let status = unsafe { acacia_data_load(id.as_ptr(), id.len() as i32, std::ptr::null(), 8) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "payload_ptr: null pointer with length 8");
}

#[test]
fn load_ref_null_ptr() {
    let status = acacia_data_load_ref(None);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
}

/// A null id with length 0 is the empty id, so eviction reaches the world
/// lookup instead of a pointer error.
#[test]
fn evict_null_empty_id_reads_as_empty() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_data_evict(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn reload_null_ptr() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_data_reload(std::ptr::null(), 0, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_no_world_returns_internal_error() {
    let id = "test-id";
    let payload = bake("type = \"X\"\n");
    // SAFETY: `id` and `payload` are live for their whole lengths.
    let status = unsafe { acacia_data_load(id.as_ptr(), id.len() as i32, payload.as_ptr(), payload.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn evict_no_world_returns_internal_error() {
    let id = "test-id";
    // SAFETY: `id` is live for `id.len()` bytes.
    let status = unsafe { acacia_data_evict(id.as_ptr(), id.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn register_project_settings_rejects_bad_buffers_and_blank_strings() {
    let key = "combat";
    let ty = "CombatSettings";
    // SAFETY: negative length is rejected before reading.
    let status = unsafe { acacia_data_register_project_settings(key.as_ptr(), -1, ty.as_ptr(), ty.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "key_ptr: negative length -1");

    // SAFETY: blank key is rejected before consulting any world.
    let status = unsafe { acacia_data_register_project_settings(std::ptr::null(), 0, ty.as_ptr(), ty.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);

    // SAFETY: live UTF-8 buffers without a bound world return InternalError.
    let status =
        unsafe { acacia_data_register_project_settings(key.as_ptr(), key.len() as i32, ty.as_ptr(), ty.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(peek_last_error(), "no world pointer set");
}
