use super::{mixer, options, value};
use crate::SnapshotData;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::loaded_asset;
use std::sync::Arc;

fn snapshot(asset: u64) -> Result<Arc<SnapshotData>, StatusCode> {
    loaded_asset::<SnapshotData>(asset)
        .ok_or_else(|| value::invalid("asset is not a loaded AudioSnapshotAsset"))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_register(asset: u64) -> StatusCode {
    let snapshot = match snapshot(asset) {
        Ok(data) => data,
        Err(status) => return status,
    };
    mixer::mutate(|mixer| mixer.register_snapshot(&snapshot))
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_activate(
    name: *const u8,
    len: i32,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    mixer::mutate(|mixer| {
        mixer.activate_snapshot(name, options::resolve_fade(fade_ms as f32 / 1000.0, shape)?)
    })
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_deactivate(
    name: *const u8,
    len: i32,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    mixer::mutate(|mixer| {
        mixer.deactivate_snapshot(name, options::resolve_fade(fade_ms as f32 / 1000.0, shape)?)
    })
}

/// # Safety
/// `name` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_is_active(name: *const u8, len: i32) -> u8 {
    let name = match unsafe { value::name(name, len) } {
        Ok(name) => name,
        Err(_) => return super::FFI_ERROR_BOOL,
    };
    mixer::read(|mixer| Ok(u8::from(mixer.snapshot_active(name)))).unwrap_or(super::FFI_ERROR_BOOL)
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_get_name(
    asset: u64,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    snapshot(asset)
        .map(|data| unsafe { value::copy_text(&data.name, out, capacity) })
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_get_fade_in(asset: u64) -> f32 {
    snapshot(asset)
        .map(|data| data.fade_in_seconds)
        .unwrap_or(f32::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_get_fade_out(asset: u64) -> f32 {
    snapshot(asset)
        .map(|data| data.fade_out_seconds)
        .unwrap_or(f32::NAN)
}
