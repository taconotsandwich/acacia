use acacia_scripting_core::StatusCode;

use crate::ffi::asset::{
    acacia_asset_handle_add_ref, acacia_asset_handle_error, acacia_asset_handle_progress, acacia_asset_handle_release,
    acacia_asset_handle_state,
};

#[test]
fn handle_state_invalid_returns_invalid_sentinel() {
    let state = acacia_asset_handle_state(99999);
    assert_eq!(state, u8::MAX);
}

#[test]
fn handle_progress_invalid_returns_negative() {
    let progress = acacia_asset_handle_progress(99999);
    assert_eq!(progress, -1.0);
}

#[test]
fn handle_error_invalid_returns_negative() {
    let mut buffer = [0u8; 16];
    // SAFETY: `buffer` is `buffer.len()` writable bytes.
    let len = unsafe { acacia_asset_handle_error(99999, buffer.as_mut_ptr(), buffer.len() as i32) };
    assert_eq!(len, -1);
}

#[test]
fn handle_error_negative_len_returns_negative() {
    let mut buffer = [0u8; 16];
    // SAFETY: the export rejects the negative length before writing `buffer`.
    let len = unsafe { acacia_asset_handle_error(99999, buffer.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

#[test]
fn handle_release_invalid_returns_error() {
    let status = acacia_asset_handle_release(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn handle_add_ref_invalid_returns_error() {
    let status = acacia_asset_handle_add_ref(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}
