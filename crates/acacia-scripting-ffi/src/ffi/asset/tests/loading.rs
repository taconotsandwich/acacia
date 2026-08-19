use acacia_core::AssetId;
use acacia_scripting_core::StatusCode;

use crate::ffi::asset::{acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref};

#[test]
fn asset_load_null_key_returns_invalid() {
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load(std::ptr::null(), 0, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_null_out_returns_invalid() {
    let key = "test";
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_negative_len_returns_invalid() {
    let key = "test";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load(key.as_ptr(), -1, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_blank_key_returns_invalid() {
    let key = " ";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_non_utf8_key_returns_invalid() {
    // A lone continuation byte: the key never becomes a `&str`, so the call is
    // refused before any world is consulted.
    let key = [0x80u8];
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_no_world_returns_error() {
    let key = "textures/hero.png";
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn asset_load_ref_null_id_returns_invalid() {
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_ref(std::ptr::null(), &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_null_out_returns_invalid() {
    let bytes = [0u8; 16];
    let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_empty_id_returns_invalid() {
    let bytes = [0u8; 16];
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), &mut out) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_no_world_returns_error() {
    let id = AssetId::new();
    let mut out: u64 = 0;
    let status = unsafe { acacia_asset_load_ref(id.uuid().as_bytes().as_ptr(), &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn asset_reload_ref_negative_len_returns_invalid() {
    let id = AssetId::new();
    let data = b"after";
    let status =
        unsafe { acacia_asset_reload_ref(id.uuid().as_bytes().as_ptr(), data.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_null_id_returns_invalid() {
    let data = b"after";
    let status =
        unsafe { acacia_asset_reload_ref(std::ptr::null(), data.as_ptr(), data.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_no_world_returns_error() {
    let id = AssetId::new();
    let data = b"after";
    let status = unsafe {
        acacia_asset_reload_ref(
            id.uuid().as_bytes().as_ptr(),
            data.as_ptr(),
            data.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}
