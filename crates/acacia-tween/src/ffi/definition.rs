use super::error::{boundary, status};
use crate::{TweenClip, wire};
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use std::sync::{Arc, atomic::Ordering};

/// Prepare a reusable symbolic definition independently of a world or playback.
///
/// # Safety
/// bytes must contain length readable bytes and output must be writable aligned
/// pointer storage. Release each successful definition ownership exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_create(
    bytes: *const u8,
    length: u32,
    output: *mut *mut u8,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null()
            || length == 0
            || length > 16 * 1024 * 1024
            || output.is_null()
            || !output.is_aligned()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies the checked writable pointer and bounded bytes.
        unsafe {
            output.write(core::ptr::null_mut());
        }
        // SAFETY: caller guarantees length readable bytes for this call.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        let clip = match TweenClip::deserialize(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        if let Err(error) = clip.prepared() {
            return status(error);
        }
        // SAFETY: the valid output receives one exclusively owned box.
        unsafe {
            output.write(Box::into_raw(Box::new(clip)).cast());
        }
        StatusCode::Ok
    })
}

/// Instantiate prepared structure with fresh targets and callback IDs.
///
/// # Safety
/// definition is an unreleased definition pointer; bytes contains length readable
/// bytes (or is null when length is zero). output is writable aligned storage.
/// On success, release the playback lease exactly once. Callback ownership
/// transfers only on success; a definition never owns managed callback IDs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_play(
    definition: *const u8,
    bytes: *const u8,
    length: u32,
    observer: u64,
    output: *mut *mut u8,
) -> StatusCode {
    boundary(|| {
        let definition = definition.cast::<TweenClip>();
        if definition.is_null()
            || !definition.is_aligned()
            || output.is_null()
            || !output.is_aligned()
            || observer == 0
            || length > 16 * 1024 * 1024
            || bytes.is_null() && length != 0
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides valid writable output pointer storage.
        unsafe {
            output.write(core::ptr::null_mut());
        }
        let bytes = if length == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees the bounded readable slice.
            unsafe { core::slice::from_raw_parts(bytes, length as usize) }
        };
        // SAFETY: the caller retains definition ownership throughout this call.
        let clip = unsafe { &*definition };
        let bindings = match wire::bindings::decode(bytes, observer, clip) {
            Ok(bindings) => bindings,
            Err(error) => return status(error),
        };
        if let Err(error) = wire::bindings::validate_usage(clip, &bindings) {
            return status(error);
        }
        write_world(|world| match clip.play_with(world, &bindings) {
            Ok(handle) => {
                let lease = crate::runtime::observe(world, handle.id())
                    .ok()
                    .flatten()
                    .expect("a playback that was just admitted is live");
                lease.managed_observer.store(observer, Ordering::Release);
                // SAFETY: transfers one Arc ownership to the checked output pointer.
                unsafe {
                    output.write(Arc::into_raw(lease).cast_mut().cast());
                }
                StatusCode::Ok
            }
            Err(error) => status(error),
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release one prepared definition without affecting its running playbacks.
///
/// # Safety
/// definition is null or an unreleased owned definition pointer, with no
/// concurrent read or play using this ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_release(definition: *mut u8) -> StatusCode {
    boundary(|| {
        if definition.is_null() {
            return StatusCode::Ok;
        }
        let definition = definition.cast::<TweenClip>();
        if !definition.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller transfers exactly one live box ownership.
        drop(unsafe { Box::from_raw(definition) });
        StatusCode::Ok
    })
}
