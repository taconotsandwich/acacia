use std::mem::MaybeUninit;

use acacia_core::AssetId;
use acacia_scripting_core::StatusCode;

use crate::ffi::asset::{acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref};

/// Load `key` through the by-key entry point into a fresh handle slot.
fn load(key: &[u8]) -> StatusCode {
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: `key` is a live slice of `key.len()` bytes.
    unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, Some(&mut out)) }
}

#[test]
fn asset_load_null_key_returns_invalid() {
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_asset_load(std::ptr::null(), 0, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_null_out_returns_invalid() {
    let key = "test";
    // SAFETY: `key` is a live UTF-8 string of `key.len()` bytes.
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, None) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_negative_len_returns_invalid() {
    let key = "test";
    let mut out = MaybeUninit::<u64>::uninit();
    // SAFETY: the export rejects the negative length before reading `key`.
    let status = unsafe { acacia_asset_load(key.as_ptr(), -1, Some(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_blank_key_returns_invalid() {
    assert_eq!(load(b" "), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_non_utf8_key_returns_invalid() {
    // A lone continuation byte: the key never becomes a `&str`, so the call is
    // refused before any world is consulted.
    assert_eq!(load(&[0x80]), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_no_world_returns_error() {
    assert_eq!(load(b"textures/hero.png"), StatusCode::InternalError);
}

#[test]
fn asset_load_ref_null_id_returns_invalid() {
    let mut out = MaybeUninit::<u64>::uninit();
    let status = acacia_asset_load_ref(None, Some(&mut out));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_null_out_returns_invalid() {
    let bytes = [0u8; 16];
    let status = acacia_asset_load_ref(Some(&bytes), None);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_empty_id_returns_invalid() {
    let bytes = [0u8; 16];
    let mut out = MaybeUninit::<u64>::uninit();
    let status = acacia_asset_load_ref(Some(&bytes), Some(&mut out));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_no_world_returns_error() {
    let id = AssetId::new();
    let mut out = MaybeUninit::<u64>::uninit();
    let status = acacia_asset_load_ref(Some(id.uuid().as_bytes()), Some(&mut out));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn asset_reload_ref_negative_len_returns_invalid() {
    let id = AssetId::new();
    let data = b"after";
    // SAFETY: the export rejects the negative length before reading `data`.
    let status = unsafe { acacia_asset_reload_ref(Some(id.uuid().as_bytes()), data.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_null_id_returns_invalid() {
    let data = b"after";
    // SAFETY: `data` is a live slice of `data.len()` bytes.
    let status = unsafe { acacia_asset_reload_ref(None, data.as_ptr(), data.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_no_world_returns_error() {
    let id = *AssetId::new().uuid().as_bytes();
    let data = b"after";
    // SAFETY: `data` is a live slice of `data.len()` bytes.
    let status = unsafe { acacia_asset_reload_ref(Some(&id), data.as_ptr(), data.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}
