use crate::device::mixer;
use crate::value;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi as abi;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::loaded_asset;
use std::sync::Arc;

fn snapshot(asset: u64) -> Result<Arc<AudioSnapshot>, StatusCode> {
    loaded_asset::<AudioSnapshot>(asset).ok_or_else(|| value::invalid("asset is not a loaded AudioSnapshotAsset"))
}

/// The shape number that leaves a fade to the snapshot.
const AUTHORED: u8 = u8::MAX;

fn fade(fade_ms: u32, shape: u8) -> Result<Option<AudioFade>, AudioError> {
    if shape == AUTHORED {
        return Ok(None);
    }
    crate::conversions::fade::resolve_fade(fade_ms as f32 / 1000.0, shape).map(Some)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_register(asset: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let snapshot = match snapshot(asset) {
            Ok(data) => data,
            Err(status) => return status,
        };
        mixer::mutate(|mixer| mixer.register_snapshot(&snapshot))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_activate(
    name: *const u8,
    len: i32,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        mixer::mutate(|mixer| mixer.activate_snapshot(name, fade(fade_ms, shape)?))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_deactivate(
    name: *const u8,
    len: i32,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        mixer::mutate(|mixer| mixer.deactivate_snapshot(name, fade(fade_ms, shape)?))
    })
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_is_active(name: *const u8, len: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = match value::name("name", unsafe { abi::utf8(name, len) }) {
            Ok(name) => name,
            Err(_) => return super::FFI_ERROR_BOOL,
        };
        mixer::read(|mixer| Ok(u8::from(mixer.snapshot_active(name)))).unwrap_or(super::FFI_ERROR_BOOL)
    })
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_snapshot_get_name(asset: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        snapshot(asset)
            .map(|data| {
                // SAFETY: the caller passes `out` as null or writable for
                // `capacity` bytes, as this export's contract states.
                let out = unsafe { abi::query_out_slice(out, capacity) };
                value::copy_text(&data.name, out)
            })
            .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_get_fade_in(asset: u64) -> f32 {
    acacia_ffi_abi::guard(|| snapshot(asset).map(|data| data.fade_in_seconds).unwrap_or(f32::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_snapshot_get_fade_out(asset: u64) -> f32 {
    acacia_ffi_abi::guard(|| snapshot(asset).map(|data| data.fade_out_seconds).unwrap_or(f32::NAN))
}
