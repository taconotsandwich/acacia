use std::mem::MaybeUninit;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;

use crate::ffi::asset::{
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload, acacia_group_dispose,
    acacia_group_error_count, acacia_group_error_id, acacia_group_error_message,
    acacia_group_failed_count, acacia_group_has_failed, acacia_group_is_complete,
    acacia_group_loaded_count, acacia_group_total_count,
};

/// Call the by-label load entry point for `label`.
fn load_label(label: &str, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, out) }
}

/// Call the preload entry point for `label`.
fn preload(label: &str, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, out) }
}

#[test]
fn asset_load_label_null_returns_invalid() {
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_asset_load_label(std::ptr::null(), 0, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_null_out_returns_invalid() {
    assert_eq!(load_label("level_1", None), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_negative_len_returns_invalid() {
    let label = "level_1";
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: the export rejects the negative length before reading `label`.
    let status = unsafe { acacia_asset_load_label(label.as_ptr(), -1, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_blank_returns_invalid() {
    let mut out = MaybeUninit::<u64>::uninit();
    assert_eq!(load_label(" ", Some(&mut out)), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_no_world_returns_error() {
    let mut out = MaybeUninit::<u64>::uninit();
    assert_eq!(
        load_label("level_1", Some(&mut out)),
        StatusCode::InternalError
    );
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
    let mut id = MaybeUninit::<[u8; 16]>::uninit();
    let status = acacia_group_error_id(99999, 0, Some(&mut id));
    assert_eq!(status, StatusCode::InvalidArgument);

    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is `bytes.len()` writable bytes.
    let len =
        unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(len, -1);

    // SAFETY: the export rejects the negative length before writing `bytes`.
    let len = unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

#[test]
fn group_error_negative_index_returns_error() {
    let mut id = MaybeUninit::<[u8; 16]>::uninit();
    let status = acacia_group_error_id(99999, -1, Some(&mut id));
    assert_eq!(status, StatusCode::InvalidArgument);

    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is `bytes.len()` writable bytes.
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
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_asset_preload(std::ptr::null(), 0, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_null_out_returns_invalid() {
    assert_eq!(preload("level_1", None), StatusCode::InvalidArgument);
}

#[test]
fn preload_negative_len_returns_invalid() {
    let label = "level_1";
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: the export rejects the negative length before reading `label`.
    let status = unsafe { acacia_asset_preload(label.as_ptr(), -1, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_blank_label_returns_invalid() {
    let mut out = MaybeUninit::<u64>::uninit();
    assert_eq!(preload(" ", Some(&mut out)), StatusCode::InvalidArgument);
}

#[test]
fn preload_no_world_returns_error() {
    let mut out = MaybeUninit::<u64>::uninit();
    assert_eq!(
        preload("level_1", Some(&mut out)),
        StatusCode::InternalError
    );
}

#[test]
fn load_group_null_out_returns_invalid() {
    let status = acacia_asset_load_group(1, None);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_group_no_world_returns_error() {
    let mut out = MaybeUninit::<u64>::uninit();
    let status = acacia_asset_load_group(1, Some(&mut out));
    assert_eq!(status, StatusCode::InternalError);
}
