use super::{
    TweenIdFfi,
    error::{boundary, status},
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use acacia_scripting_core::{abi::ArgError, report};
use acacia_tween::{TweenClip, wire};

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
    mut output: Out<'_, *mut u8>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(core::ptr::null_mut());

        // SAFETY: caller guarantees length readable bytes for this call.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let clip = match TweenClip::deserialize(bytes) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        if let Err(error) = clip.prepare() {
            return status(error);
        }
        output.write(Box::into_raw(Box::new(clip)).cast());
        StatusCode::Ok
    })
}

/// Instantiate prepared structure with fresh targets and callback IDs.
///
/// # Safety
/// definition is an unreleased definition pointer; bytes contains length readable
/// bytes (or is null when length is zero). output is writable aligned storage.
/// output receives the new playback's identity. Callback ownership
/// transfers only on success; a definition never owns managed callback IDs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_definition_play(
    definition: *const u8,
    bytes: *const u8,
    length: u32,
    mut output: Out<'_, TweenIdFfi>,
) -> StatusCode {
    boundary(|| {
        let definition = definition.cast::<TweenClip>();
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if definition.is_null() || !definition.is_aligned() || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(TweenIdFfi::default());

        let bytes = if length == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees the bounded readable slice.
            match unsafe { slice(bytes, length) } {
                Ok(bytes) => bytes,
                Err(err) => return report("bytes", err),
            }
        };
        // SAFETY: the caller retains definition ownership throughout this call.
        let clip = unsafe { &*definition };
        let bindings = match wire::bindings::decode(bytes, clip) {
            Ok(bindings) => bindings,
            Err(error) => return status(error),
        };
        if let Err(error) = wire::bindings::validate_usage(clip, &bindings) {
            return status(error);
        }
        write_world(|world| match clip.play_with(world, &bindings) {
            Ok(handle) => {
                output.write(handle.id().into());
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
