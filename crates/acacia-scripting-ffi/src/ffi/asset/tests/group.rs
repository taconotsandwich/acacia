use acacia_scripting_core::StatusCode;

use crate::ffi::asset::{
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload, acacia_group_dispose,
    acacia_group_error_count, acacia_group_error_id, acacia_group_error_message,
    acacia_group_failed_count, acacia_group_has_failed, acacia_group_is_complete,
    acacia_group_loaded_count, acacia_group_total_count,
};

#[test]
fn asset_load_label_null_returns_invalid() {
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_label(std::ptr::null(), 0, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_null_out_returns_invalid() {
    let label = "level_1";
    let status = unsafe {
        acacia_asset_load_label(label.as_ptr(), label.len() as i32, std::ptr::null_mut())
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_negative_len_returns_invalid() {
    let label = "level_1";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_label(label.as_ptr(), -1, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_blank_returns_invalid() {
    let label = " ";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_no_world_returns_error() {
    let label = "level_1";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn group_is_complete_invalid_returns_negative() {
    let complete = acacia_group_is_complete(99999);
    assert_eq!(complete, -1);
}

#[test]
fn group_has_failed_invalid_returns_negative() {
    let failed = acacia_group_has_failed(99999);
    assert_eq!(failed, -1);
}

#[test]
fn group_counts_invalid_return_negative() {
    assert_eq!(acacia_group_total_count(99999), -1);
    assert_eq!(acacia_group_loaded_count(99999), -1);
    assert_eq!(acacia_group_failed_count(99999), -1);
    assert_eq!(acacia_group_error_count(99999), -1);
}

#[test]
fn group_error_invalid_returns_error() {
    let mut bytes = [0u8; 16];
    let status = unsafe { acacia_group_error_id(99999, 0, bytes.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let len =
        unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(len, -1);

    let len = unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

#[test]
fn group_error_negative_index_returns_error() {
    let mut bytes = [0u8; 16];
    let status = unsafe { acacia_group_error_id(99999, -1, bytes.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let len =
        unsafe { acacia_group_error_message(99999, -1, bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(len, -1);
}

#[test]
fn group_dispose_invalid_returns_error() {
    let status = acacia_group_dispose(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_null_label_returns_invalid() {
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_preload(std::ptr::null(), 0, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_null_out_returns_invalid() {
    let label = "level_1";
    let status =
        unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_negative_len_returns_invalid() {
    let label = "level_1";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_preload(label.as_ptr(), -1, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_blank_label_returns_invalid() {
    let label = " ";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_no_world_returns_error() {
    let label = "level_1";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn load_group_null_out_returns_invalid() {
    let status = unsafe { acacia_asset_load_group(1, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_group_no_world_returns_error() {
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_group(1, &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}
